//! `core-rs` library: the P3 core shell (pools, auth double check, HTTP pipeline, list queries).
//!
//! The binary (`src/main.rs`) is a thin CLI around [`app::dispatch`] and [`state::AppState`];
//! everything testable lives here so integration tests can drive the same code the server runs.
//!
//! Port map:
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`config`] | `core-back/lib/env/index.ts`, `engine/workers/productionRuntime.ts` |
//! | [`state`] | `core-back/index.ts:294-390`, `lib/storageEngine/index.ts` |
//! | [`auth`] | `core-back/api/middleware/authDoubleCheck.ts`, `lib/auth/revocation.ts`, `mtlsGuard.ts` |
//! | [`http`] | `core-back/index.ts:40-191`, `lib/error/index.ts`, `lib/rawBody/index.ts` |
//! | [`logging`] | `core-back/lib/requestLogger/index.ts` |
//! | [`health`] | `core-back/index.ts:111-153` and the channel health handlers |
//! | [`routes`] | `core-back/api/index.ts` router mounts and every route policy |
//!
//! The report chrome default reconciliation is implemented in
//! [`routes::report_host::startup`] as a best-effort helper; `serve()` must call it after
//! `AppState::connect` (see that module's docs for the exact one-line call).

#![forbid(unsafe_code)]
#![recursion_limit = "512"]
// The error that crosses the HTTP boundary is `pg_http::ApiError` (the wire envelope with its
// `code`/`message`/`details` strings). Boxing it at every handler would obscure the call sites for
// no runtime benefit: a request produces at most one error and the value is moved into the
// response.
#![allow(clippy::result_large_err)]

pub mod app;
pub mod auth;
pub mod cli;
pub mod config;
pub mod health;
pub mod http;
pub mod logging;
pub mod metrics_gauges;
pub mod migrate;
pub mod mock_gateway;
pub mod routes;
pub mod security;
pub mod seed;
pub mod state;
pub mod synthetic_seed;
pub mod worker_ports;
pub mod worker_runtime;
pub mod worker_transports;
pub mod workers;
