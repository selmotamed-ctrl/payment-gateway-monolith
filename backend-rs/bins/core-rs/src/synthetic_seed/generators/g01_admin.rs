//! Generator 01 — platform staff, the system drafter, velocity rules and AML rules.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/01_adminAndStaffGenerator.ts`.
//!
//! Every seat carries the SAME flat authority list and maker/checker flags the bootstrap CLI and
//! the baseline seed use (`scripts/createAdminPlan.ts`). The previous TypeScript generator wrote a
//! nested map that `parseAuthorities` ignored, so every staff member resolved to zero authorities;
//! this port uses the flat list from the start.
//!
//! The disabled system drafter reuses the id of the runtime-created row when it exists
//! (`ensureSystemAutomationUser` runs before the context loads references). Generating a second id
//! for the same unique e-mail made the `users` chunk skip the row and later approvals violated
//! `approval_requests_maker_user_id_fkey` (the 2026-11-27 fresh-deploy defect).

use crate::synthetic_seed::builders::add_days;
use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;

/// The 13 platform seats (`PLATFORM_SEATS`).
pub const PLATFORM_SEATS: [&str; 13] = [
    "GATEWAY_ADMIN",
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "FINANCE",
    "OPERATOR",
    "OPERATOR",
    "OPERATOR",
    "OPERATOR",
    "COMPLIANCE",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
];

/// The flat authority list of a role (`ROLE_AUTHORITIES`).
#[must_use]
pub fn role_authorities(role: &str) -> &'static [&'static str] {
    match role {
        "GATEWAY_ADMIN" => &[
            "gateway:read",
            "gateway:write",
            "gateway:test",
            "sandbox:read",
            "sandbox:write",
            "settings:read",
            "settings:write",
            "report_engine:run",
        ],
        "SECURITY_ADMIN" => &[
            "security:read",
            "security:write",
            "credential:read",
            "credential:write",
            "settings:read",
            "settings:write",
            "system:storage:read",
            "system:storage:admin",
            "system:storage:legal-hold",
            "sandbox:read",
            "sandbox:write",
            "sandbox:secrets",
            "sandbox:global_reset",
            "approval:read",
            "approval:check",
            "approval:write",
            "report_engine:run",
        ],
        "FINANCE" => &[
            "finance:read",
            "finance:write",
            "commission:write",
            "cashout:review",
            "dispute:read",
            "dispute:write",
            "reconciliation:read",
            "reconciliation:write",
            "velocity:read",
            "velocity:write",
            "approval:read",
            "approval:check",
            "approval:write",
            "case:read",
            "operator:read",
            "report_engine:run",
        ],
        "COMPLIANCE" => &[
            "compliance:read",
            "compliance:write",
            "aml:review",
            "report:review",
            "aml.read_confidential",
            "approval:read",
            "approval:check",
            "approval:write",
            "case:read",
            "operator:read",
            "merchant:read",
            "merchant:write",
            "kyb:read",
            "kyb:write",
            "report_engine:run",
        ],
        "MLRO" => &[
            "aml:read",
            "aml:write",
            "aml:release",
            "report:approve",
            "aml.read_confidential",
            "approval:read",
            "approval:check",
            "approval:write",
            "case:read",
            "operator:read",
            "merchant:read",
            "kyb:read",
            "kyb:write",
            "report_engine:run",
        ],
        "OPERATOR" => &[
            "attempt:read",
            "attempt:inquire",
            "case:read",
            "case:write",
            "merchant:read",
            "kyb:read",
            "kyb:write",
            "report_engine:run",
        ],
        "SUPPORT" => &[
            "merchant:read",
            "attempt:read",
            "case:read",
            "report_engine:run",
        ],
        _ => &[],
    }
}

/// The maker/checker flags of a role (`ROLE_FLAGS`).
#[must_use]
pub fn role_flags(role: &str) -> (bool, bool) {
    match role {
        "GATEWAY_ADMIN" => (true, false),
        "SECURITY_ADMIN" => (true, true),
        "FINANCE" => (false, true),
        "COMPLIANCE" => (false, true),
        "MLRO" => (false, true),
        "OPERATOR" => (true, false),
        "SUPPORT" => (false, false),
        _ => (false, false),
    }
}

/// `staffEmail`.
#[must_use]
pub fn staff_email(namespace: &str, role: &str, index: usize) -> String {
    format!(
        "{}.{index}@{namespace}.pg.internal",
        role.to_ascii_lowercase().replace('_', ".")
    )
}

/// Runs generator 01.
pub fn generate_admin_and_staff(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let start = ctx.timeline.start;
    let namespace = ctx.config.namespace.clone();
    let mut index = 0_usize;
    for role in PLATFORM_SEATS {
        index += 1;
        let created_at = add_days(start, ctx.rng.int(0, 60));
        let (is_maker, is_checker) = role_flags(role);
        let status = if role == "SUPPORT" {
            "INVITED"
        } else {
            "ACTIVE"
        };
        let id = ctx.next_id("user")?;
        let email = staff_email(&namespace, role, index);
        let authorities: Vec<serde_json::Value> = role_authorities(role)
            .iter()
            .map(|authority| serde_json::Value::String((*authority).to_string()))
            .collect();
        let badges: Vec<serde_json::Value> = [
            if is_maker { Some("maker") } else { None },
            if is_checker { Some("checker") } else { None },
        ]
        .into_iter()
        .flatten()
        .map(|badge| serde_json::Value::String(badge.to_string()))
        .collect();
        let academy = serde_json::json!({
            "completedModules": ctx.rng.int(1, 6),
            "quizScores": {"aml": ctx.rng.int(60, 100), "pci": ctx.rng.int(60, 100)},
            "badges": badges,
        });
        crate::push_row!(
            ctx.dataset.users,
            Row::new()
                .set("id", id.clone())
                .set("createdAt", created_at)
                .set("updatedAt", created_at)
                .set("merchantId", Field::Null)
                .set("email", email.clone())
                .set("phone", Field::Null)
                .set("passwordHash", Field::Null)
                .set("role", role.to_string())
                .set("authoritiesMap", serde_json::Value::Array(authorities))
                .set("appScopeIds", Field::Null)
                .set("isMaker", is_maker)
                .set("isChecker", is_checker)
                .set("mfaRequired", true)
                .set("mfaSecretCiphertext", Field::Null)
                .set("invitationTokenHash", Field::Null)
                .set("invitationExpiresAt", Field::Null)
                .set("invitedById", Field::Null)
                .set("status", status.to_string())
                .set("academyProgressJson", academy),
        );
        crate::push_row!(
            ctx.dataset.user_identities,
            Row::new()
                .set("id", ctx.next_id("identity")?)
                .set("createdAt", created_at)
                .set("updatedAt", created_at)
                .set("userId", id.clone())
                .set("kind", "EMAIL")
                .set("identifierNormalized", email.clone())
                .set("providerSubject", Field::Null)
                .set(
                    "verifiedAt",
                    if status == "ACTIVE" {
                        Field::from(created_at)
                    } else {
                        Field::Null
                    },
                )
                .set("isPrimary", true)
                .set(
                    "lastUsedAt",
                    if status == "ACTIVE" {
                        Field::from(add_days(ctx.timeline.end, -ctx.rng.int(0, 3)))
                    } else {
                        Field::Null
                    },
                ),
        );
        ctx.refs
            .admin_users
            .push(crate::synthetic_seed::context::UserRef {
                id,
                email,
                role: role.to_string(),
            });
    }

    // The automation identity that drafts chargebacks and SUSPENSE refunds. The runtime may have
    // created the row already: reuse its database-assigned id.
    let existing_system = ctx
        .refs
        .admin_users
        .iter()
        .find(|user| user.email == pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL)
        .map(|user| user.id.clone());
    let system_id = match existing_system {
        Some(id) => id,
        None => ctx.next_id("user")?,
    };
    crate::push_row!(
        ctx.dataset.users,
        Row::new()
            .set("id", system_id.clone())
            .set("createdAt", start)
            .set("updatedAt", start)
            .set("merchantId", Field::Null)
            .set("email", pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL)
            .set("phone", Field::Null)
            .set("passwordHash", Field::Null)
            .set("role", "OPERATOR")
            .set("authoritiesMap", serde_json::json!({}))
            .set("appScopeIds", serde_json::json!([]))
            .set("isMaker", false)
            .set("isChecker", false)
            .set("mfaRequired", false)
            .set("mfaSecretCiphertext", Field::Null)
            .set("invitationTokenHash", Field::Null)
            .set("invitationExpiresAt", Field::Null)
            .set("invitedById", Field::Null)
            .set("status", "DISABLED")
            .set("academyProgressJson", Field::Null),
    );
    ctx.meta.system_user_id = Some(system_id);

    // Velocity rules: tight per-customer limits that REJECT, wide merchant/rail limits that FLAG.
    let velocity: [(&str, i64, i64, &str, &str); 7] = [
        ("END_CLIENT_IP", 900, 12, "15000.0000", "REJECT"),
        ("END_CLIENT_PHONE", 3_600, 8, "20000.0000", "REJECT"),
        ("END_CLIENT_CARD", 3_600, 6, "15000.0000", "REJECT"),
        ("MERCHANT", 3_600, 1_500, "750000.0000", "FLAG"),
        ("APPLICATION", 3_600, 1_200, "500000.0000", "FLAG"),
        ("RAIL", 3_600, 20_000, "5000000.0000", "FLAG"),
        ("LINK", 3_600, 40, "100000.0000", "FLAG"),
    ];
    for (scope_type, window_seconds, max_count, max_amount, action) in velocity {
        let created_at = add_days(start, ctx.rng.int(0, 30));
        let max_amount = crate::synthetic_seed::money::decimal_of(max_amount)?;
        crate::push_row!(
            ctx.dataset.velocity_rules,
            Row::new()
                .set("id", ctx.next_id("velocity")?)
                .set("createdAt", created_at)
                .set("updatedAt", created_at)
                .set("scopeType", scope_type.to_string())
                .set("scopeValue", Field::Null)
                .set("windowSeconds", window_seconds)
                .set("maxCount", max_count)
                .set("maxAmount", max_amount)
                .set("action", action.to_string())
                .set("active", true)
                .set("version", 1_i64)
                .set("effectiveFrom", created_at)
                .set("effectiveTo", Field::Null)
                .set("approvalRequestId", Field::Null),
        );
    }

    // AML rules with the parameter keys `AmlRuleEngine.evaluateRule` reads.
    let rules: [(&str, &str, &str, serde_json::Value, &str, &str); 5] = [
        (
            "AML-SINGLE-LARGE",
            "Single large transaction",
            "SINGLE_AMOUNT",
            serde_json::json!({"min_amount": "20000.0000", "currency": "LYD"}),
            "HOLD",
            "HIGH",
        ),
        (
            "AML-STRUCTURING",
            "Structuring below the CBL threshold",
            "STRUCTURING",
            serde_json::json!({"threshold": "500000.0000", "band_percent": 10, "min_count": 3, "window_seconds": 86_400}),
            "CASE_ONLY",
            "CRITICAL",
        ),
        (
            "AML-CUMULATIVE",
            "Cumulative 24h window",
            "CUMULATIVE_WINDOW",
            serde_json::json!({"max_amount": "5000000.0000", "max_count": 5000, "window_seconds": 86_400}),
            "FLAG",
            "MEDIUM",
        ),
        (
            "AML-RISK-TIER",
            "High risk tier large payment",
            "RISK_TIER",
            serde_json::json!({"tier": "HIGH", "min_amount": "30000.0000"}),
            "HOLD",
            "HIGH",
        ),
        (
            "AML-COUNTERPARTY",
            "High risk counterparty country",
            "COUNTERPARTY_COUNTRY",
            serde_json::json!({"countries": ["KP", "IR", "SY"], "mode": "DENY"}),
            "BLOCK",
            "CRITICAL",
        ),
    ];
    for (code, name, rule_type, params, action, severity) in rules {
        let rule_code = format!("{code}-{}", ctx.config.namespace).to_uppercase();
        crate::push_row!(
            ctx.dataset.aml_rules,
            Row::new()
                .set("id", ctx.next_id("aml-rule")?)
                .set("createdAt", start)
                .set("updatedAt", start)
                .set("code", rule_code)
                .set("name", name.to_string())
                .set("ruleType", rule_type.to_string())
                .set(
                    "scope",
                    serde_json::json!({"rail": null, "merchantId": null}),
                )
                .set("params", params)
                .set("action", action.to_string())
                .set("baseSeverity", severity.to_string())
                .set("active", true)
                .set("version", 1_i64)
                .set("effectiveFrom", start)
                .set("effectiveTo", Field::Null)
                .set("approvalRequestId", Field::Null),
        );
    }

    // Reporting rules and notification templates belong to the baseline seed (duplicating them
    // produced double filings and silently dropped template rows in TypeScript).
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::SeedReferences;

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g01".to_string(),
                namespace: "synthv1".to_string(),
                volumes: PROFILES.compact,
                now,
            },
            SeedReferences::default(),
        )
    }

    #[test]
    fn staff_seats_and_rules_are_generated() {
        let mut ctx = context();
        generate_admin_and_staff(&mut ctx).expect("generator");
        // 13 seats + the system drafter.
        assert_eq!(ctx.dataset.users.len(), 14);
        assert_eq!(ctx.dataset.user_identities.len(), 13);
        assert_eq!(ctx.dataset.velocity_rules.len(), 7);
        assert_eq!(ctx.dataset.aml_rules.len(), 5);
        let support = ctx
            .dataset
            .users
            .iter()
            .find(|row| row.text("role") == Some("SUPPORT"))
            .expect("support seat");
        assert_eq!(support.text("status"), Some("INVITED"));
        let system = ctx
            .dataset
            .users
            .iter()
            .find(|row| row.text("email") == Some(pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL))
            .expect("system user");
        assert_eq!(system.text("status"), Some("DISABLED"));
        assert_eq!(ctx.meta.system_user_id.as_deref(), system.id());
    }

    #[test]
    fn roles_have_flat_authorities_and_flags() {
        assert!(role_authorities("MLRO").contains(&"aml:release"));
        assert_eq!(role_flags("SECURITY_ADMIN"), (true, true));
        assert_eq!(role_flags("FINANCE"), (false, true));
        assert_eq!(
            staff_email("ns", "GATEWAY_ADMIN", 2),
            "gateway.admin.2@ns.pg.internal"
        );
    }

    #[test]
    fn existing_system_user_id_is_reused() {
        let mut ctx = context();
        ctx.refs
            .admin_users
            .push(crate::synthetic_seed::context::UserRef {
                id: "00000000-0000-7000-8000-00000000abcd".to_string(),
                email: pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL.to_string(),
                role: "OPERATOR".to_string(),
            });
        generate_admin_and_staff(&mut ctx).expect("generator");
        assert_eq!(
            ctx.meta.system_user_id.as_deref(),
            Some("00000000-0000-7000-8000-00000000abcd")
        );
    }
}
