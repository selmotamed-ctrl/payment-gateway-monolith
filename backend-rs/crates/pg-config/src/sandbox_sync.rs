//! Reference-data synchronization planner from LIVE to SANDBOX (`E-F19`).
//!
//! Ensures sandbox environments stay aligned on gateway catalogs, flow versions, currencies,
//! feature flags, compliance policies, and regional calendars while strictly blocking any
//! LIVE transactional, ledger, credential, PII, or token table from entering sandbox.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Safe reference/catalog tables permitted for `pgctl sandbox sync` (`E-F19`).
pub const SANDBOX_SYNC_SAFE_TABLES: [&str; 12] = [
    "currencies",
    "config_definitions",
    "worker_controls",
    "feature_flags",
    "retry_policies",
    "sla_policies",
    "case_types",
    "aml_policies",
    "jurisdictions",
    "business_calendar",
    "regulator_profiles",
    "gateways",
];

/// Sensitive/transactional tables that MUST NEVER be synced from LIVE into SANDBOX (`E-F19`).
pub const SANDBOX_SYNC_FORBIDDEN_TABLES: [&str; 14] = [
    "users",
    "merchants",
    "wallets",
    "gl_accounts",
    "journal_entries",
    "journal_lines",
    "payment_attempts",
    "payment_attempt_details",
    "payment_links",
    "api_tokens",
    "refresh_token_families",
    "credential_sets",
    "audit_logs",
    "pii_access_logs",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxSyncPlan {
    pub allowed_tables: Vec<String>,
    pub skipped_tables: Vec<String>,
    pub rejected_tables: Vec<String>,
    pub dry_run: bool,
}

/// Filter requested tables for `sandbox sync`, strictly rejecting any PII, credential,
/// token, merchant-balance, or ledger table (`E-F19`).
#[must_use]
pub fn plan_sandbox_sync(requested_tables: &[&str], dry_run: bool) -> SandboxSyncPlan {
    let safe: BTreeSet<&str> = SANDBOX_SYNC_SAFE_TABLES.into_iter().collect();
    let forbidden: BTreeSet<&str> = SANDBOX_SYNC_FORBIDDEN_TABLES.into_iter().collect();

    if requested_tables.is_empty() {
        return SandboxSyncPlan {
            allowed_tables: SANDBOX_SYNC_SAFE_TABLES
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            skipped_tables: Vec::new(),
            rejected_tables: Vec::new(),
            dry_run,
        };
    }

    let mut allowed_tables = Vec::new();
    let mut skipped_tables = Vec::new();
    let mut rejected_tables = Vec::new();

    for raw in requested_tables {
        let name = raw.trim();
        if forbidden.contains(name) {
            rejected_tables.push(name.to_owned());
        } else if safe.contains(name) {
            allowed_tables.push(name.to_owned());
        } else {
            skipped_tables.push(name.to_owned());
        }
    }

    SandboxSyncPlan {
        allowed_tables,
        skipped_tables,
        rejected_tables,
        dry_run,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_sync_blocks_live_pii_and_ledger_tables() {
        let plan = plan_sandbox_sync(
            &[
                "currencies",
                "feature_flags",
                "users",
                "journal_entries",
                "unknown_tbl",
            ],
            true,
        );
        assert_eq!(plan.allowed_tables, vec!["currencies", "feature_flags"]);
        assert_eq!(plan.rejected_tables, vec!["users", "journal_entries"]);
        assert_eq!(plan.skipped_tables, vec!["unknown_tbl"]);
        assert!(plan.dry_run);
    }
}
