//! Admin write routes, split by resource family (P7).
//!
//! Each submodule owns its own file and `routes()` table; this aggregator only concatenates them so
//! parallel agents never edit a shared registration function.

#![forbid(unsafe_code)]

pub mod aml;
pub mod catalog;
pub mod finance;
pub mod gateway_lifecycle;
pub mod merchants;
pub mod ops;
pub mod settings;
pub mod spec_importer;
pub mod system;
pub mod users;

use super::MountedRoute;

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let mut routes = Vec::new();
    routes.extend(merchants::routes());
    routes.extend(ops::routes());
    routes.extend(finance::routes());
    routes.extend(catalog::routes());
    routes.extend(gateway_lifecycle::routes());
    routes.extend(spec_importer::routes());
    routes.extend(aml::routes());
    routes.extend(settings::routes());
    routes.extend(system::routes());
    routes.extend(users::routes());
    routes
}
