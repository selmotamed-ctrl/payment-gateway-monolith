//! Synthetic operational-history seeder (P9-T06), owned by the `synthetic-seeder` agent.
//!
//! Ports `core-back/prisma/syntheticSeeder/**` (profiles, reference loading, generators 01-12,
//! bulk writer, invariants and the post-seed audit). The core binary wires
//! `core-rs seed synthetic` after the agent exposes `run(profile, seed_key, pool)`.
//!
//! # Shape of the port
//!
//! The TypeScript seeder is a two-phase program:
//!
//! 1. generators build a deterministic in-memory graph ([`dataset::Dataset`], 56 collections)
//!    from a seed-keyed PRNG ([`prng::Prng`]) and a Tripoli-UTC+2 timeline
//!    ([`timeline::Timeline`]);
//! 2. [`audit`] checks the whole graph (relations, lifecycle, ledger math, shards, maker-checker,
//!    reconciliation, volumes), [`sync::encrypt_pending_secrets`] fills the Vault columns,
//!    [`writer::bulk_write`] inserts it in foreign-key order, the read models are projected and
//!    the post-seed audit compares the database with the dataset and the SQL drift.
//!
//! The Rust port keeps that split. Rows are [`dataset::Row`] maps of typed [`dataset::Field`]
//! values so money stays [`rust_decimal::Decimal`] and timestamps stay `chrono::NaiveDateTime`
//! from generation to binding; nothing is serialised through JSON and back on the hot path.
//!
//! # Delivered slice (2026-11-28, completed 2026-11-29)
//!
//! * references, context, ids, PRNG, timeline, catalogue, money and lifecycle helpers;
//! * generators 01 (admin/staff/rules), 02 (merchants/onboarding/wallets/applications),
//!   03 (gateway lifecycle + route health), 04 (links/attempts/step logs/inbound events),
//!   05 (engine-template ledger + gapless per-shard sequencing, shard rows and checkpoints),
//!   06 (reconciliation runs/items + settlement sweeps), 07 (refunds/disputes/cash-outs/manual
//!   adjustments), 08 (AML/governance queues) and 09 (operator cases);
//! * the bulk writer for every generated collection (topological order, 2 500-row chunks,
//!   `unnest` upserts for shard rows and checkpoints);
//! * the full invariant suite and the post-seed audit (they operate on the whole dataset);
//! * the object-storage enrichment (KYB previews/owner documents/revalidations/review dates and the
//!   reconciliation statement CSVs) through the real pgos1 vault;
//! * the completed-run registry, the five-layer safety gate (layers 1-4 plus the Fake Rails
//!   handshake for plain-HTTP test servers) and the read-model projection.
//!
//! The binary wires `core-rs seed synthetic` through [`cli`], which ports the TypeScript
//! environment surface to flags (with the environment as the default) and adds `--dry-run`,
//! `--reset-marker` and volume overrides for labs.
//!
//! # Example
//!
//! ```no_run
//! use core_rs::synthetic_seed::{run, SyntheticSeedOptions};
//!
//! # async fn demo(pool: &sqlx::PgPool) -> Result<(), core_rs::synthetic_seed::SyntheticSeedError> {
//! let options = SyntheticSeedOptions::from_env()?;
//! let summary = run(pool, &options).await?;
//! println!("{} attempts, {} journal lines, drift {}", summary.attempts, summary.journal_lines, summary.drift);
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
// The seeder is generated code shaped like its TypeScript source: the formatter arguments are
// inline where it reads better, and the long generator functions intentionally carry many
// parameters. These are style-only lints; correctness lints stay enabled.
#![allow(
    clippy::collapsible_if,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::uninlined_format_args
)]

pub mod audit;
pub mod builders;
pub mod catalog;
pub mod cli;
pub mod config;
pub mod context;
pub mod dataset;
pub mod enrich;
pub mod error;
pub mod generators;
pub mod ids;
pub mod invariants;
pub mod ledger;
pub mod ledger_templates;
pub mod lifecycle;
pub mod money;
pub mod objstore;
pub mod prng;
pub mod registry;
pub mod runner;
pub mod safety;
pub mod sync;
pub mod timeline;
pub mod writer;

#[cfg(test)]
mod db_tests;

pub use config::{
    ProfileVolumes, SafetyConfig, SyntheticProfile, SyntheticSeedConfig, SyntheticSeedOptions,
    PROFILES,
};
pub use context::{AttemptKind, AttemptMeta, GatewayTruth, MerchantInfo, OwnershipMode};
pub use dataset::{Dataset, Field, Row};
pub use error::SyntheticSeedError;
pub use registry::{reset_completed_seed_run, CompletedSeedRun, SYNTHETIC_SEED_SCOPE};
pub use runner::{dry_run, run, SyntheticSeedPlan, SyntheticSeedSummary};
pub use writer::TableWriteReport;
