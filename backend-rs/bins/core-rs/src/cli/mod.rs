//! Operator CLIs (P7-T09 / P9-T07 / P6-T06 / P8-T07).
//!
//! The TypeScript scripts run inside `core-back` with Prisma and the shared env. The Rust binary
//! exposes them as `core-rs admin …`, `core-rs cases …`, `core-rs audit …`, `core-rs ledger …` and
//! `core-rs comms …`; exit codes are the plan's (0 success, 1 failure, 2 usage, 3 precondition
//! failed).

#![forbid(unsafe_code)]

pub mod admin;
pub mod audit;
pub mod cases;
pub mod comms;
pub mod ledger;
