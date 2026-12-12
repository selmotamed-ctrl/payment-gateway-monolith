//! Multi-machine lab harness (port of `deploy/test-matrix` and the deploy-stress scenarios).
//!
//! The lab is a declarative description of machines, their roles and the scenarios to exercise.
//! Everything is derived from that document:
//!
//! - [`model`] parses and validates the JSON/TOML description (schema, role completeness, literal
//!   secrets, path hygiene);
//! - [`plan`] derives deterministic topologies (port allocation, legacy T1-T8 aliases), resolves
//!   the intensity preset and renders the `deploy.env` projection plus the ordered step list;
//! - [`remote`] is the only module that talks to a host: SSH with pinned host keys, sudo on stdin
//!   and a redactor over every string that leaves the runner;
//! - [`bootstrap`] verifies the machines, writes the disposable-lab marker, authorises the peer
//!   keys, provisions the object store/vault and converges the D5 storage provisioners over SSH;
//! - [`gates`] evaluates the health, PgBouncer, Redis, migration, backup/restore, ledger,
//!   object-storage and per-role TLS gates with PASS/FAIL/SKIP semantics (SKIP never counts as a
//!   pass);
//! - [`run`] executes the selected scenarios (deploy, no-op redeploy, storage only, backup and
//!   restore, object-storage parity, rolling restart, pin, chaos, host loss);
//! - [`report`] writes the redacted JSON and Markdown report under
//!   `backend-rs/tools/lab/reports/<run-id>/`.
//!
//! The harness never prints a secret: values are resolved from the lab secrets file (0600) or an
//! environment variable the description names, and every command output is filtered through
//! [`crate::ssh::Redactor`] before it reaches a log line or a report.

#![forbid(unsafe_code)]
#![allow(unused_imports)]
// The harness surface is deliberately broader than the commands wired today: the gates, plan and
// report types are used by the scenario engine, the tests and the next `pgctl stress` port.
#![allow(dead_code)]

pub mod bootstrap;
pub mod gates;
pub mod model;
pub mod plan;
pub mod remote;
pub mod report;
pub mod run;
pub mod secrets;

pub use model::{
    canonical_json, hash_value, load_lab_document, parse_lab_document, validate_document,
    IntensityPreset, LabDocument, LabError, LabProblem, LabRole, ScenarioKind, Severity,
};
pub use plan::{
    build_plan, derive_topologies, render_deploy_env, resolve_intensity, select_topologies,
    DerivedTopology, LabPlan, ResolvedIntensity,
};
pub use remote::{LabRunner, LabRunnerOptions, SshLabRunner};
pub use secrets::LabSecrets;
