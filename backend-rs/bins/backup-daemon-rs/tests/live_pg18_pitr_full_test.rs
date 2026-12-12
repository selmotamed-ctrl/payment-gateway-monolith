//! Entry point for the full PostgreSQL 18 PITR lab (real base backup + archived WAL + two
//! restores). The previous scratch-cluster smoke remains in `live_pg18_pitr_test.rs`; this target
//! is the proof required by P9-T03.
//!
//! Run (manual, needs a non-root user and PostgreSQL 18):
//! `PG_BIN_DIR=/usr/lib/postgresql/18/bin cargo test -p backup-daemon-rs \
//!    --test live_pg18_pitr_full_test -- --ignored --nocapture`

#[path = "lab/live_pg18_pitr.rs"]
mod live_pg18_pitr;
