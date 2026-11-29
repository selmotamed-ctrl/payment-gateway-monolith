//! Best-effort Report Studio startup tasks (P8-T02).
//!
//! Port of the fire-and-forget call in `core-back/index.ts:379`:
//!
//! ```ts
//! void reconcileReportChromeDefaults().catch((error) => { console.warn(...); });
//! ```
//!
//! A major engine deploy can leave a stored header/footer default that this engine cannot run.
//! The reconciliation revokes those defaults (never deletes the row) so the migration page is not
//! the only way to recover. It is deliberately best-effort: a database error or a locked table
//! must never stop the process from serving reports.
//!
//! ## Wiring
//!
//! `serve()` owns the ordering. After `AppState::connect(...)` succeeds and before (or while) the
//! listener is bound, add exactly one line:
//!
//! ```ignore
//! core_rs::routes::report_host::startup::reconcile_report_chrome_defaults_best_effort(&state).await;
//! ```
//!
//! The call is awaited so `serve()` can log the returned count; it never panics. If a
//! non-blocking startup is preferred, wrap the same call in `tokio::spawn` with a cloned
//! `Arc<AppState>`.

#![forbid(unsafe_code)]

use tracing::{info, warn};

use crate::state::AppState;

/// `reconcileReportChromeDefaults()` with the TS "best-effort" failure policy.
///
/// Revokes every platform and merchant header/footer default whose stored engine/spec version is
/// not runnable by this engine. The reconcile runs in one transaction inside
/// [`crate::seed::chrome::reconcile_chrome_defaults`]; this wrapper only turns a failure into a
/// warning and reports the count.
///
/// Returns the number of revoked defaults (`0` on a failure).
pub async fn reconcile_report_chrome_defaults_best_effort(state: &AppState) -> usize {
    match crate::seed::chrome::reconcile_chrome_defaults(&state.pools.main).await {
        Ok(revoked) => {
            if revoked.is_empty() {
                info!("report chrome defaults are compatible; nothing revoked");
            } else {
                warn!(
                    count = u64::try_from(revoked.len()).unwrap_or(u64::MAX),
                    "report engine revoked incompatible chrome default(s)"
                );
            }
            revoked.len()
        }
        Err(error) => {
            warn!(
                error = %error,
                "report chrome default reconciliation skipped"
            );
            0
        }
    }
}
