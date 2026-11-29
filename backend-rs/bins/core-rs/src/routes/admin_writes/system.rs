//! Admin system writes: intentionally empty.
//!
//! The `adminSystem.ts` writes were split by the resource they touch instead of living in this
//! placeholder:
//!
//! - notification-template versioning, background-job requeue and notification retry are mounted by
//!   [`crate::routes::admin_system::writes`] (the module that owns the matching reads);
//! - backup trigger/policy/drill and the object-storage legal-hold/maintenance writes are mounted by
//!   [`crate::routes::admin_extras::writes`];
//! - Platform Settings, the communication test delivery and the settings restore are mounted by
//!   [`crate::routes::admin_writes::settings`].
//!
//! Registering any of them here as well would duplicate a policy and fail the route-registry gate,
//! so this module returns an empty table.

#![forbid(unsafe_code)]

use crate::routes::MountedRoute;

/// Routes owned by this module (none; see the module docs).
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    Vec::new()
}
