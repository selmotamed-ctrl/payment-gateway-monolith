//! The security hardening modules of the core shell (track S).
//!
//! | Module | Plan item | TypeScript source |
//! | :--- | :--- | :--- |
//! | [`schema_gate`] | S-DB-01 | `core-back/lib/security/schemaVersion.ts` |
//! | [`plane_fence`] | platform.sandbox | `core-back/engine/PlaneFenceGuard.ts` |
//! | [`transport`] | the historical compatibility note | `core-back/lib/env/index.ts` (`MTLS_REQUIRED`) |
//! | [`mfa`] | S-SEC-04 | `authDoubleCheck.ts` `resolveSessionPrincipal` + route guard |
//! | [`pan`] | S-SEC-07 | `core-back/lib/security/panGuard.ts` (new in both trees) |
//! | [`ops`] | S-OPS-01/04/05 | `lib/requestLogger/index.ts`, `lib/env/index.ts` |
//! | [`metrics`] | S-OPS-02 | Rust only (additive) |
//!
//! The module is registered from `src/lib.rs` as `pub mod security;`. Route modules are owned by
//! other agents; the exact wiring each one needs is documented on the helper it must call.

#![forbid(unsafe_code)]

pub mod authz;
pub mod metrics;
pub mod mfa;
pub mod ops;
pub mod pan;
pub mod plane_fence;
pub mod schema_gate;
pub mod transport;
