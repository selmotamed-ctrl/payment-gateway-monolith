//! The closed admin authority catalogue, functional domain groups and advisory SoD rules.
//!
//! One authoritative source of truth for every staff authority key the platform understands. The
//! `core-rs` role management routes serve this catalogue to the admin portal, validate role and
//! user authority payloads against it, and enforce that a maker never grants an authority they do
//! not hold (`*` requires `*`).
//!
//! The catalogue replaces the ad-hoc list in `cli::admin::admin_all_authorities()`. It keeps the
//! 51 previously granted keys and adds the three RBAC keys (`role:read`, `role:write`,
//! `role:assign`). The wildcard `*` stays in the settings group but is isolated by the UI.

#![forbid(unsafe_code)]

use serde::Serialize;
use serde_json::{json, Value};

/// Access level of one authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdminAuthorityLevel {
    Read,
    Write,
    Approve,
    Admin,
}

/// One canonical staff authority.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminAuthority {
    pub key: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub level: AdminAuthorityLevel,
    pub sensitive: bool,
    pub maker_checker: bool,
    pub ui_screens: &'static [&'static str],
}

/// One functional domain group.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminAuthorityGroup {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub accent_token: &'static str,
    pub authority_keys: &'static [&'static str],
}

#[allow(clippy::too_many_arguments)]
const fn a(
    key: &'static str,
    group: &'static str,
    title: &'static str,
    description: &'static str,
    level: AdminAuthorityLevel,
    sensitive: bool,
    maker_checker: bool,
    ui_screens: &'static [&'static str],
) -> AdminAuthority {
    AdminAuthority {
        key,
        group,
        title,
        description,
        level,
        sensitive,
        maker_checker,
        ui_screens,
    }
}

/// The 58 canonical keys (the 51 legacy operational keys, `role:read`, `role:write`,
/// `role:assign`, the four Sandbox control authorities and the `*` wildcard).
pub const ADMIN_AUTHORITY_CATALOGUE: &[AdminAuthority] = &[
    // 1. onboarding
    a("merchant:read", "onboarding", "Read merchants", "View the merchant directory, onboarding applications and KYB progress.", AdminAuthorityLevel::Read, false, false, &["Merchants"]),
    a("merchant:write", "onboarding", "Manage merchants", "Propose merchant profile, risk and lifecycle changes for checker approval.", AdminAuthorityLevel::Write, true, true, &["Merchants"]),
    a("kyb:read", "onboarding", "Read KYB", "Inspect KYB documents, beneficial owners and review history.", AdminAuthorityLevel::Read, false, false, &["KYB", "Join requests"]),
    a("kyb:write", "onboarding", "Review KYB", "Approve or reject KYB evidence and request replacements or revalidation.", AdminAuthorityLevel::Write, true, true, &["KYB", "Join requests"]),
    // 2. operations
    a("attempt:read", "operations", "Read attempts", "View payment attempts, their lifecycle and gateway references.", AdminAuthorityLevel::Read, false, false, &["Transactions"]),
    a("attempt:inquire", "operations", "Inquire at gateway", "Run a live status inquiry against the payment gateway for an attempt.", AdminAuthorityLevel::Write, false, false, &["Transactions"]),
    a("case:read", "operations", "Read operator cases", "Open the operator case queue and its timeline.", AdminAuthorityLevel::Read, false, false, &["Operator cases"]),
    a("case:write", "operations", "Manage operator cases", "Acknowledge, annotate, resolve and reopen operator cases.", AdminAuthorityLevel::Write, false, false, &["Operator cases"]),
    a("operator:read", "operations", "Read support workspaces", "Use the support-facing read surfaces across merchant operations.", AdminAuthorityLevel::Read, false, false, &["Operator cases"]),
    a("operator:write", "operations", "Act on support workspaces", "Take support actions that are not finance or compliance decisions.", AdminAuthorityLevel::Write, false, false, &["Operator cases"]),
    a("dispute:read", "operations", "Read disputes", "View dispute intake, evidence and chargeback status.", AdminAuthorityLevel::Read, false, false, &["Disputes"]),
    a("dispute:write", "operations", "Manage disputes", "Submit evidence, accept or contest disputes and record outcomes.", AdminAuthorityLevel::Write, false, false, &["Disputes"]),
    // 3. finance
    a("finance:read", "finance", "Read finance", "View profitability, liquidity, settlement and ledger figures.", AdminAuthorityLevel::Read, false, false, &["Finance", "Ledger"]),
    a("finance:write", "finance", "Propose finance adjustments", "Propose ledger adjustments, refunds and chargeback corrections for checker approval.", AdminAuthorityLevel::Write, true, true, &["Adjustments"]),
    a("cashout:read", "finance", "Read cash-outs", "View merchant payout requests and settlement batches.", AdminAuthorityLevel::Read, false, false, &["Cash-outs"]),
    a("cashout:review", "finance", "Process cash-outs", "Review and execute merchant payout requests after approval checks.", AdminAuthorityLevel::Approve, true, true, &["Cash-outs"]),
    a("commission:read", "finance", "Read pricing", "View commission profiles, tiers and effective pricing.", AdminAuthorityLevel::Read, false, false, &["Pricing & limits"]),
    a("commission:write", "finance", "Propose pricing", "Propose commission profiles and tier changes for checker approval.", AdminAuthorityLevel::Write, true, true, &["Pricing & limits"]),
    a("velocity:read", "finance", "Read velocity rules", "View velocity caps and limit utilisation.", AdminAuthorityLevel::Read, false, false, &["Pricing & limits"]),
    a("velocity:write", "finance", "Propose velocity rules", "Propose velocity caps and limit rules for checker approval.", AdminAuthorityLevel::Write, true, true, &["Pricing & limits"]),
    a("reconciliation:read", "finance", "Read reconciliation", "View statement imports, match results and outstanding breaks.", AdminAuthorityLevel::Read, false, false, &["Reconciliation"]),
    a("reconciliation:write", "finance", "Reconcile statements", "Upload statements, run matching and resolve reconciliation breaks.", AdminAuthorityLevel::Write, true, true, &["Reconciliation"]),
    // 4. compliance
    a("compliance:read", "compliance", "Read compliance", "View compliance queues and non-confidential AML context.", AdminAuthorityLevel::Read, false, false, &["AML"]),
    a("compliance:write", "compliance", "Manage compliance", "Open and progress compliance reviews and draft regulatory returns.", AdminAuthorityLevel::Write, true, true, &["AML", "Regulatory reports"]),
    a("aml:read", "compliance", "Read AML cases", "View AML cases and screening results.", AdminAuthorityLevel::Read, false, false, &["AML"]),
    a("aml:write", "compliance", "Investigate AML", "Record AML investigation notes and propose case decisions.", AdminAuthorityLevel::Write, true, true, &["AML"]),
    a("aml:review", "compliance", "Review AML", "Review and progress AML case workflows.", AdminAuthorityLevel::Write, true, true, &["AML"]),
    a("aml:release", "compliance", "Release AML holds", "Release AML holds and confidential decisions; restricted to the MLRO track.", AdminAuthorityLevel::Approve, true, true, &["AML"]),
    a("aml.read_confidential", "compliance", "Read confidential AML", "Read confidential AML metadata and case narratives.", AdminAuthorityLevel::Read, true, false, &["AML"]),
    // 5. reporting
    a("report:review", "reporting", "Review reports", "Review draft reports and prepare them for filing.", AdminAuthorityLevel::Read, false, false, &["AML reports", "Report studio"]),
    a("report:approve", "reporting", "Approve reports", "Approve and file regulatory reports; reserved for the MLRO track.", AdminAuthorityLevel::Approve, true, true, &["AML reports"]),
    a("report_engine:run", "reporting", "Run reports", "Run published report-engine reports and download the output.", AdminAuthorityLevel::Read, false, false, &["Reports"]),
    a("report_engine:author", "reporting", "Author reports", "Open the Report Studio, draft report specifications and manage chrome.", AdminAuthorityLevel::Write, false, false, &["Reports", "Report studio"]),
    // 6. gateways
    a("gateway:read", "gateways", "Read gateways", "View gateways, rails, routes and credential-set metadata.", AdminAuthorityLevel::Read, false, false, &["Gateways", "Routes"]),
    a("gateway:write", "gateways", "Configure gateways", "Create and change gateway, rail, route and flow configuration.", AdminAuthorityLevel::Write, true, true, &["Gateways", "Routes"]),
    a("gateway:test", "gateways", "Test gateways", "Run connectivity and credential health probes against a gateway.", AdminAuthorityLevel::Write, false, false, &["Gateways"]),
    a("credential:read", "gateways", "Read credentials", "View credential-set metadata (secrets stay encrypted and masked).", AdminAuthorityLevel::Read, false, false, &["Credential sets"]),
    a("credential:write", "gateways", "Manage credentials", "Create, rotate and revoke gateway credential sets.", AdminAuthorityLevel::Write, true, true, &["Credential sets"]),
    // 7. governance
    a("approval:read", "governance", "Read approvals", "View the four-eyes approval queue and its history.", AdminAuthorityLevel::Read, false, false, &["Approvals"]),
    a("approval:check", "governance", "Approve changes", "Act as a checker and approve or reject governed changes.", AdminAuthorityLevel::Approve, true, false, &["Approvals"]),
    a("approval:write", "governance", "Propose governed changes", "Create governed change requests as a maker.", AdminAuthorityLevel::Write, false, false, &["Approvals"]),
    // 8. identity
    a("user:read", "identity", "Read users", "View staff accounts, invitations and their access.", AdminAuthorityLevel::Read, false, false, &["Users"]),
    a("user:write", "identity", "Manage users", "Invite staff and propose role, status and authority changes.", AdminAuthorityLevel::Write, true, true, &["Users"]),
    a("role:read", "identity", "Read roles", "View access roles, their authorities and assigned users.", AdminAuthorityLevel::Read, false, false, &["Roles"]),
    a("role:write", "identity", "Manage roles", "Create, edit, archive and delete access roles for checker approval.", AdminAuthorityLevel::Write, true, true, &["Roles"]),
    a("role:assign", "identity", "Assign roles", "Assign access roles and direct authority overrides to staff users.", AdminAuthorityLevel::Write, true, true, &["Users", "Roles"]),
    // 9. security
    a("security:read", "security", "Read security", "View backups, restore drills, audit log and storage health.", AdminAuthorityLevel::Read, false, false, &["Backups", "Audit log", "Object storage"]),
    a("security:write", "security", "Manage security", "Run backups and drills, manage the platform and security settings.", AdminAuthorityLevel::Write, true, true, &["Backups", "Audit log", "Object storage"]),
    a("system:storage:read", "security", "Read object storage", "View storage objects, quarantine and access logs.", AdminAuthorityLevel::Read, false, false, &["Object storage"]),
    a("system:storage:admin", "security", "Administer object storage", "Run storage maintenance, retention and quarantine actions.", AdminAuthorityLevel::Admin, true, true, &["Object storage"]),
    a("system:storage:legal-hold", "security", "Legal hold", "Place and lift legal holds on evidence objects (dual control).", AdminAuthorityLevel::Admin, true, true, &["Object storage"]),
    a("sandbox:read", "security", "Read Sandbox", "View the isolated Sandbox plane, its merchants, Fake Rails control center and diagnostics.", AdminAuthorityLevel::Read, false, false, &["Sandbox"]),
    a("sandbox:write", "security", "Manage Sandbox", "Seed Sandbox data, edit wallets, links, payments, scenarios and Fake Rails test state.", AdminAuthorityLevel::Write, true, false, &["Sandbox"]),
    a("sandbox:secrets", "security", "Read Fake Rails account secrets", "View and manage emulator test accounts, credentials and clearing details.", AdminAuthorityLevel::Read, true, false, &["Sandbox"]),
    a("sandbox:global_reset", "security", "Run Sandbox resets", "Run destructive merchant, account and global Sandbox resets.", AdminAuthorityLevel::Admin, true, false, &["Sandbox"]),
    // 10. settings
    a("settings:read", "settings", "Read settings", "View platform settings, templates and checkout support configuration.", AdminAuthorityLevel::Read, false, false, &["Platform settings"]),
    a("settings:write", "settings", "Manage settings", "Change platform settings and notification templates (audited).", AdminAuthorityLevel::Write, true, true, &["Platform settings"]),
    a("*", "settings", "Super-admin wildcard", "Every authority on the platform. Grant only with the highest scrutiny; it cannot be granted by a non-wildcard holder.", AdminAuthorityLevel::Admin, true, false, &["All screens"]),
];

pub const ADMIN_AUTHORITY_GROUPS: &[AdminAuthorityGroup] = &[
    AdminAuthorityGroup {
        id: "onboarding",
        title: "Onboarding & Merchants",
        description:
            "Merchant directory, onboarding applications, KYB evidence and lifecycle decisions.",
        icon: "mdi-storefront-outline",
        accent_token: "--pg-cat-onboarding",
        authority_keys: &["merchant:read", "merchant:write", "kyb:read", "kyb:write"],
    },
    AdminAuthorityGroup {
        id: "operations",
        title: "Payments & Operations",
        description: "Transaction monitoring, rail inquiries, operator cases and dispute intake.",
        icon: "mdi-swap-horizontal-circle-outline",
        accent_token: "--pg-cat-operations",
        authority_keys: &[
            "attempt:read",
            "attempt:inquire",
            "case:read",
            "case:write",
            "operator:read",
            "operator:write",
            "dispute:read",
            "dispute:write",
        ],
    },
    AdminAuthorityGroup {
        id: "finance",
        title: "Finance & Settlement",
        description:
            "Adjustments, cash-outs, pricing/velocity proposals and ledger reconciliation.",
        icon: "mdi-cash-multiple",
        accent_token: "--pg-cat-finance",
        authority_keys: &[
            "finance:read",
            "finance:write",
            "cashout:read",
            "cashout:review",
            "commission:read",
            "commission:write",
            "velocity:read",
            "velocity:write",
            "reconciliation:read",
            "reconciliation:write",
        ],
    },
    AdminAuthorityGroup {
        id: "compliance",
        title: "Compliance & AML",
        description: "AML investigations, confidential decisions and compliance returns.",
        icon: "mdi-scale-balance",
        accent_token: "--pg-cat-compliance",
        authority_keys: &[
            "compliance:read",
            "compliance:write",
            "aml:read",
            "aml:write",
            "aml:review",
            "aml:release",
            "aml.read_confidential",
        ],
    },
    AdminAuthorityGroup {
        id: "reporting",
        title: "Reporting & Studio",
        description: "Report review, regulatory filing and the report authoring studio.",
        icon: "mdi-file-chart-outline",
        accent_token: "--pg-cat-reporting",
        authority_keys: &[
            "report:review",
            "report:approve",
            "report_engine:run",
            "report_engine:author",
        ],
    },
    AdminAuthorityGroup {
        id: "gateways",
        title: "Gateways & Credentials",
        description: "Gateway configuration, rail testing and encrypted credential sets.",
        icon: "mdi-connection",
        accent_token: "--pg-cat-gateways",
        authority_keys: &[
            "gateway:read",
            "gateway:write",
            "gateway:test",
            "credential:read",
            "credential:write",
        ],
    },
    AdminAuthorityGroup {
        id: "governance",
        title: "Approvals & Governance",
        description: "The four-eyes queue and acting as a maker or checker.",
        icon: "mdi-clipboard-check-outline",
        accent_token: "--pg-cat-governance",
        authority_keys: &["approval:read", "approval:check", "approval:write"],
    },
    AdminAuthorityGroup {
        id: "identity",
        title: "Users & Role Management",
        description: "Staff accounts, reusable access roles and direct authority overrides.",
        icon: "mdi-shield-account-outline",
        accent_token: "--pg-cat-identity",
        authority_keys: &[
            "user:read",
            "user:write",
            "role:read",
            "role:write",
            "role:assign",
        ],
    },
    AdminAuthorityGroup {
        id: "security",
        title: "Security & Storage Vault",
        description:
            "Backups, audit log, object storage, Sandbox control and legal evidence holds.",
        icon: "mdi-shield-lock-outline",
        accent_token: "--pg-cat-security",
        authority_keys: &[
            "security:read",
            "security:write",
            "system:storage:read",
            "system:storage:admin",
            "system:storage:legal-hold",
            "sandbox:read",
            "sandbox:write",
            "sandbox:secrets",
            "sandbox:global_reset",
        ],
    },
    AdminAuthorityGroup {
        id: "settings",
        title: "Platform Settings & Wildcard",
        description: "Platform configuration, checkout help and the super-admin wildcard.",
        icon: "mdi-cog-outline",
        accent_token: "--pg-cat-settings",
        authority_keys: &["settings:read", "settings:write", "*"],
    },
];

/// Every canonical key, in catalogue order.
#[must_use]
pub fn catalogue_keys() -> Vec<&'static str> {
    ADMIN_AUTHORITY_CATALOGUE
        .iter()
        .map(|entry| entry.key)
        .collect()
}

/// True when the key belongs to the closed catalogue.
#[must_use]
pub fn is_known_admin_authority(key: &str) -> bool {
    ADMIN_AUTHORITY_CATALOGUE
        .iter()
        .any(|entry| entry.key == key)
}

/// Unknown keys, de-duplicated and sorted.
#[must_use]
pub fn unknown_admin_authorities(keys: &[String]) -> Vec<String> {
    let mut unknown: Vec<String> = keys
        .iter()
        .filter(|key| !is_known_admin_authority(key))
        .cloned()
        .collect();
    unknown.sort();
    unknown.dedup();
    unknown
}

/// Closed-catalogue guard for every staff authority payload.
pub fn assert_known_admin_authorities(keys: &[String]) -> Result<(), Vec<String>> {
    let unknown = unknown_admin_authorities(keys);
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(unknown)
    }
}

/// Nobody may grant an authority they do not hold; `*` requires `*`.
#[must_use]
pub fn non_grantable_admin_authorities(held: &[String], requested: &[String]) -> Vec<String> {
    let holds_wildcard = held.iter().any(|entry| entry == "*");
    let mut excess: Vec<String> = requested
        .iter()
        .filter(|key| {
            if key.as_str() == "*" {
                !holds_wildcard
            } else {
                !holds_wildcard && !held.iter().any(|entry| entry == *key)
            }
        })
        .cloned()
        .collect();
    excess.sort();
    excess.dedup();
    excess
}

/// The advisory segregation-of-duties rules.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminSodRule {
    pub code: &'static str,
    pub severity: &'static str,
    pub title: &'static str,
    pub description: &'static str,
}

pub const ADMIN_SOD_RULES: &[AdminSodRule] = &[
    AdminSodRule {
        code: "SOD_FINANCE_MAKER_CHECKER",
        severity: "warning",
        title: "Finance maker and checker",
        description: "Holding finance, commission or reconciliation write together with approval:check lets one person propose and approve financial changes.",
    },
    AdminSodRule {
        code: "SOD_AML_INVESTIGATOR_MLRO",
        severity: "danger",
        title: "AML investigation and release",
        description: "Holding aml:write together with aml:release or report:approve risks unreviewed AML releases or regulatory filing.",
    },
    AdminSodRule {
        code: "SOD_SECURITY_LEGAL_HOLD",
        severity: "warning",
        title: "Security control and legal hold",
        description: "Holding security:write together with system:storage:legal-hold concentrates security administration and evidence retention.",
    },
    AdminSodRule {
        code: "SOD_WILDCARD_GRANT",
        severity: "danger",
        title: "Super-admin wildcard",
        description: "The * wildcard bypasses granular least-privilege scoping; prefer explicit domain roles.",
    },
];

/// The SoD warnings triggered by one effective authority set.
#[must_use]
pub fn sod_warnings(keys: &[String]) -> Vec<Value> {
    let has = |key: &str| keys.iter().any(|entry| entry == key);
    let any = |list: &[&str]| list.iter().any(|key| has(key));
    let mut warnings = Vec::new();
    if any(&["finance:write", "commission:write", "reconciliation:write"]) && has("approval:check")
    {
        warnings.push(sod_json(
            "SOD_FINANCE_MAKER_CHECKER",
            &[
                "finance:write",
                "commission:write",
                "reconciliation:write",
                "approval:check",
            ],
        ));
    }
    if has("aml:write") && (has("aml:release") || has("report:approve")) {
        warnings.push(sod_json(
            "SOD_AML_INVESTIGATOR_MLRO",
            &["aml:write", "aml:release", "report:approve"],
        ));
    }
    if has("security:write") && has("system:storage:legal-hold") {
        warnings.push(sod_json(
            "SOD_SECURITY_LEGAL_HOLD",
            &["security:write", "system:storage:legal-hold"],
        ));
    }
    if has("*") {
        warnings.push(sod_json("SOD_WILDCARD_GRANT", &["*"]));
    }
    warnings
}

fn sod_json(code: &str, authorities: &[&str]) -> Value {
    let rule = ADMIN_SOD_RULES
        .iter()
        .find(|rule| rule.code == code)
        .copied()
        .unwrap_or(ADMIN_SOD_RULES[0]);
    json!({
        "code": rule.code,
        "severity": rule.severity,
        "title": rule.title,
        "description": rule.description,
        "authorities": authorities,
    })
}

/// The effective additions a role change makes, for the human-readable approval diff.
#[must_use]
pub fn diff_keys(before: &[String], after: &[String]) -> (Vec<String>, Vec<String>) {
    let mut added: Vec<String> = after
        .iter()
        .filter(|key| !before.iter().any(|existing| existing == *key))
        .cloned()
        .collect();
    let mut removed: Vec<String> = before
        .iter()
        .filter(|key| !after.iter().any(|existing| existing == *key))
        .cloned()
        .collect();
    added.sort();
    removed.sort();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_closed_unique_and_grouped() {
        let keys = catalogue_keys();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len(), "duplicate catalogue key");
        let grouped: usize = ADMIN_AUTHORITY_GROUPS
            .iter()
            .map(|group| group.authority_keys.len())
            .sum();
        assert_eq!(grouped, keys.len(), "group/catalogue drift");
        for key in &keys {
            assert!(
                ADMIN_AUTHORITY_GROUPS
                    .iter()
                    .any(|group| group.authority_keys.contains(key)),
                "{key} is not in a group"
            );
        }
    }

    #[test]
    fn wildcard_requires_wildcard_and_known_keys_are_enforced() {
        assert_eq!(
            non_grantable_admin_authorities(&["user:read".into()], &["user:write".into()]),
            vec!["user:write".to_owned()]
        );
        assert!(
            non_grantable_admin_authorities(&["user:read".into()], &["user:read".into()])
                .is_empty()
        );
        assert_eq!(
            non_grantable_admin_authorities(&["*".into()], &["user:write".into()]),
            Vec::<String>::new()
        );
        assert_eq!(
            non_grantable_admin_authorities(&["user:read".into()], &["*".into()]),
            vec!["*".to_owned()]
        );
        assert_eq!(
            unknown_admin_authorities(&["user:read".into(), "nope".into()]),
            vec!["nope".to_owned()]
        );
    }

    #[test]
    fn sod_rules_fire_on_the_documented_combinations() {
        let warnings = sod_warnings(&[
            "finance:write".into(),
            "approval:check".into(),
            "aml:write".into(),
            "aml:release".into(),
            "*".into(),
        ]);
        let codes: Vec<String> = warnings
            .iter()
            .map(|warning| warning["code"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert!(codes.contains(&"SOD_FINANCE_MAKER_CHECKER".to_owned()));
        assert!(codes.contains(&"SOD_AML_INVESTIGATOR_MLRO".to_owned()));
        assert!(codes.contains(&"SOD_WILDCARD_GRANT".to_owned()));
    }
}
