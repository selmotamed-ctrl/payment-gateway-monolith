//! S-DB-01: the schema-version boot gate.
//!
//! The decision and the exact failure line live in [`pg_db::schema_gate`]; this module is the
//! core-shell entry point so `serve()` has one obvious call:
//!
//! ```ignore
//! // src/main.rs, inside `serve()`, after `AppState::connect` and before the listener binds:
//! core_rs::security::schema_gate::assert_schema_compatible(&state.pools.main)
//!     .await
//!     .map_err(io_err)?;
//! ```
//!
//! It must run before workers start and before `HttpServer::bind` (chapter 2 §19).

#![forbid(unsafe_code)]

pub use pg_db::schema_gate::{
    assert_schema_compatible, check_schema_version, read_schema_version, SchemaGateError,
    SchemaVersionIncompatible, REQUIRED_SCHEMA_MAX, REQUIRED_SCHEMA_MIN,
};
