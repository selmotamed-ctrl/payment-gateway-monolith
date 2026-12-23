//! `core-rs admin create` and `core-rs admin dev-users`.
//!
//! Ports `core-back/scripts/{createAdminPlan,create-admin,devUsersPlan,create-dev-users}.ts`.
//! The pure planning helpers are separated so they can be tested without a database; the execution
//! functions use one transaction and are idempotent like the TypeScript scripts.

#![forbid(unsafe_code)]

use chrono::Utc;
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::CoreConfig;

/// `core-rs admin …`.
#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// Create or re-provision an administrator (`create-admin.ts`).
    Create(CreateAdminArgs),
    /// Create or re-provision the development maker/checker/merchant users (`create-dev-users.ts`).
    #[command(name = "dev-users")]
    DevUsers(DevUsersArgs),
    /// Seed the deterministic UAT fixture accounts (non-production only; passwords from env).
    #[command(name = "seed-uat")]
    SeedUat(SeedUatArgs),
}

/// `admin seed-uat` takes no flags or password arguments; fixture passwords come from process env.
#[derive(Debug, Args, Default)]
pub struct SeedUatArgs {}

/// `ADMIN_*` inputs. The password is read from `ADMIN_PASSWORD` only (never argv).
#[derive(Debug, Args)]
pub struct CreateAdminArgs {
    #[arg(long, env = "ADMIN_EMAIL")]
    pub email: Option<String>,
    #[arg(long, env = "ADMIN_PHONE")]
    pub phone: Option<String>,
    #[arg(long, env = "ADMIN_ROLE")]
    pub role: Option<String>,
    #[arg(long = "no-mfa")]
    pub no_mfa: bool,
}

/// Development superusers.
#[derive(Debug, Args)]
pub struct DevUsersArgs {
    /// Prefer `DEV_PASSWORD`; the flag exists for parity with the TypeScript script.
    #[arg(long, env = "DEV_PASSWORD", hide_env_values = true)]
    pub password: Option<String>,
    #[arg(long = "admin-email", env = "DEV_ADMIN_EMAIL")]
    pub admin_email: Option<String>,
    #[arg(long = "checker-email", env = "DEV_CHECKER_EMAIL")]
    pub checker_email: Option<String>,
    #[arg(long = "merchant-email", env = "DEV_MERCHANT_EMAIL")]
    pub merchant_email: Option<String>,
    #[arg(long = "merchant-name", env = "DEV_MERCHANT_NAME")]
    pub merchant_name: Option<String>,
    /// Additional named superuser admins (all authorities, maker + checker, MFA off), e.g. the
    /// test team on a shared test server. Comma-separated in `DEV_EXTRA_ADMIN_EMAILS`.
    #[arg(
        long = "extra-admin-email",
        env = "DEV_EXTRA_ADMIN_EMAILS",
        value_delimiter = ','
    )]
    pub extra_admin_emails: Vec<String>,
    #[arg(long = "allow-production", env = "DEV_USERS_ALLOW_PRODUCTION")]
    pub allow_production: bool,
}

/// `ADMIN_ROLES` (`createAdminPlan.ts:8`).
pub const ADMIN_ROLES: [&str; 7] = [
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "COMPLIANCE",
    "MLRO",
    "OPERATOR",
    "SUPPORT",
];

/// The seeded role authorities (`prisma/seed.ts`, mirrored by `createAdminPlan.ts:18`).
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
        _ => &[
            "merchant:read",
            "attempt:read",
            "case:read",
            "report_engine:run",
        ],
    }
}

/// `ROLE_FLAGS` (`createAdminPlan.ts:32`).
#[must_use]
pub fn role_flags(role: &str) -> (bool, bool) {
    match role {
        "GATEWAY_ADMIN" | "OPERATOR" => (true, false),
        "SECURITY_ADMIN" => (true, true),
        "FINANCE" | "COMPLIANCE" | "MLRO" => (false, true),
        _ => (false, false),
    }
}

/// The password policy text.
pub const PASSWORD_POLICY: &str =
    "at least 12 characters with a lowercase letter, an uppercase letter and a digit";

/// `validatePassword` (`createAdminPlan.ts:58`).
#[must_use]
pub fn validate_password(password: &str) -> Option<String> {
    let length = password.chars().count();
    if !(12..=128).contains(&length)
        || !password.chars().any(|c| c.is_ascii_lowercase())
        || !password.chars().any(|c| c.is_ascii_uppercase())
        || !password.chars().any(|c| c.is_ascii_digit())
    {
        return Some(format!("the password must be {PASSWORD_POLICY}"));
    }
    None
}

/// A parsed `admin create` request.
#[derive(Debug, Clone, PartialEq)]
pub struct CreateAdminPlan {
    pub email: String,
    pub password: String,
    pub phone: Option<String>,
    pub role: String,
    pub mfa_required: bool,
    pub role_provided: bool,
}

/// `parseCreateAdminArgs` (env values supplied by the caller).
pub fn parse_create_admin(
    args: &CreateAdminArgs,
    password: Option<String>,
) -> Result<CreateAdminPlan, String> {
    let email = args
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "an email is required (--email or ADMIN_EMAIL)".to_owned())?
        .to_ascii_lowercase();
    if !valid_email(&email) {
        return Err(format!("'{email}' is not a valid email address"));
    }
    let password = password
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "a password is required (ADMIN_PASSWORD environment variable)".to_owned())?;
    if let Some(problem) = validate_password(&password) {
        return Err(problem);
    }
    let role_provided = args
        .role
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let role = args
        .role
        .as_deref()
        .map(|value| value.trim().to_ascii_uppercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "GATEWAY_ADMIN".to_owned());
    if !ADMIN_ROLES.contains(&role.as_str()) {
        return Err(format!(
            "'{role}' is not a valid role ({})",
            ADMIN_ROLES.join(", ")
        ));
    }
    let phone = args
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(phone) = &phone {
        let digits = phone.chars().filter(char::is_ascii_digit).count();
        if !(6..=20).contains(&digits) {
            return Err(format!("'{phone}' is not a valid phone number"));
        }
    }
    Ok(CreateAdminPlan {
        email,
        password,
        phone,
        role,
        mfa_required: !args.no_mfa,
        role_provided,
    })
}

/// The dev-user plan (`devUsersPlan.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct DevUsersPlan {
    pub password: String,
    pub admin_email: String,
    pub checker_email: String,
    pub merchant_email: String,
    pub merchant_name: String,
    pub extra_admin_emails: Vec<String>,
}

/// Parse and validate the dev-user arguments.
pub fn parse_dev_users(
    args: &DevUsersArgs,
    password: Option<String>,
) -> Result<DevUsersPlan, String> {
    let password = password
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "a password is required (--password or DEV_PASSWORD)".to_owned())?;
    if let Some(problem) = validate_password(&password) {
        return Err(problem);
    }
    let admin_email = normalized_email(
        args.admin_email
            .as_deref()
            .unwrap_or("dev-admin@payment-gateway.local"),
        "admin email",
    )?;
    let checker_email = normalized_email(
        args.checker_email
            .as_deref()
            .unwrap_or("dev-checker@payment-gateway.local"),
        "checker email",
    )?;
    let merchant_email = normalized_email(
        args.merchant_email
            .as_deref()
            .unwrap_or("dev-merchant@payment-gateway.local"),
        "merchant email",
    )?;
    let merchant_name = args
        .merchant_name
        .as_deref()
        .unwrap_or("Development Test Merchant")
        .trim()
        .to_owned();
    if merchant_name.chars().count() < 2 {
        return Err("the merchant name must be at least 2 characters".to_owned());
    }
    let mut emails = vec![&admin_email, &checker_email, &merchant_email];
    emails.sort();
    emails.dedup();
    if emails.len() != 3 {
        return Err("the admin, checker and merchant emails must be distinct".to_owned());
    }
    let mut extra_admin_emails: Vec<String> = Vec::new();
    for value in args
        .extra_admin_emails
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        let email = normalized_email(value, "extra admin email")?;
        if email == merchant_email {
            return Err(format!(
                "'{email}' is the merchant user and cannot also be an admin"
            ));
        }
        if email != admin_email && email != checker_email && !extra_admin_emails.contains(&email) {
            extra_admin_emails.push(email);
        }
    }
    Ok(DevUsersPlan {
        password,
        admin_email,
        checker_email,
        merchant_email,
        merchant_name,
        extra_admin_emails,
    })
}

/// `devUsersGuardError`.
pub fn dev_users_guard(node_env: Option<&str>, allow_production: bool) -> Option<String> {
    if node_env.unwrap_or("development") != "production" || allow_production {
        return None;
    }
    Some(
        "refusing to create development superusers in production; pass --allow-production or set DEV_USERS_ALLOW_PRODUCTION=true to opt in"
            .to_owned(),
    )
}

fn normalized_email(value: &str, label: &str) -> Result<String, String> {
    let email = value.trim().to_ascii_lowercase();
    if !valid_email(&email) {
        return Err(format!("'{value}' is not a valid {label}"));
    }
    Ok(email)
}

fn valid_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

/// Execute `admin create`.
pub async fn run_create(
    pool: &PgPool,
    args: &CreateAdminArgs,
    password: Option<String>,
) -> Result<(), String> {
    let plan = parse_create_admin(args, password)?;
    let hash = bcrypt::hash(&plan.password, 12)
        .map_err(|error| format!("password hashing failed: {error}"))?;
    let (is_maker, is_checker) = role_flags(&plan.role);
    let authorities = json!(role_authorities(&plan.role));
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&plan.email)
        .fetch_optional(pool)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(id) = existing {
        if plan.role_provided {
            sqlx::query(
                "UPDATE users SET password_hash = $2, phone = $3, status = 'ACTIVE'::\"UserStatus\",
                        mfa_required = $4, mfa_secret_ciphertext = NULL, role = $5::\"UserRole\",
                        authorities_map = $6::jsonb, is_maker = $7, is_checker = $8, updated_at = now()
                  WHERE id = $1",
            )
            .bind(id)
            .bind(&hash)
            .bind(&plan.phone)
            .bind(plan.mfa_required)
            .bind(&plan.role)
            .bind(&authorities)
            .bind(is_maker)
            .bind(is_checker)
            .execute(pool)
            .await
            .map_err(|error| error.to_string())?;
            let mut connection = pool.acquire().await.map_err(|error| error.to_string())?;
            sync_user_access_roles(&mut connection, id, &plan.role, &authorities).await?;
        } else {
            sqlx::query(
                "UPDATE users SET password_hash = $2, phone = $3, status = 'ACTIVE'::\"UserStatus\",
                        mfa_required = $4, mfa_secret_ciphertext = NULL, updated_at = now()
                  WHERE id = $1",
            )
            .bind(id)
            .bind(&hash)
            .bind(&plan.phone)
            .bind(plan.mfa_required)
            .execute(pool)
            .await
            .map_err(|error| error.to_string())?;
        }
        let role: String = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(|error| error.to_string())?;
        println!(
            "Updated {} (role {role}, status ACTIVE, mfa {}).",
            plan.email,
            if plan.mfa_required { "required" } else { "off" }
        );
    } else {
        let user_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO users (id, created_at, updated_at, email, phone, password_hash, role,
                                authorities_map, is_maker, is_checker, mfa_required, status,
                                app_scope_ids)
             VALUES ($1, now(), now(), $2, $3, $4, $5::\"UserRole\", $6::jsonb, $7, $8, $9,
                     'ACTIVE'::\"UserStatus\", '[]'::jsonb)",
        )
        .bind(user_id)
        .bind(&plan.email)
        .bind(&plan.phone)
        .bind(&hash)
        .bind(&plan.role)
        .bind(&authorities)
        .bind(is_maker)
        .bind(is_checker)
        .bind(plan.mfa_required)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
        let mut connection = pool.acquire().await.map_err(|error| error.to_string())?;
        sync_user_access_roles(&mut connection, user_id, &plan.role, &authorities).await?;
        println!(
            "Created {} (role {}, status ACTIVE, mfa {}).",
            plan.email,
            plan.role,
            if plan.mfa_required { "required" } else { "off" }
        );
    }
    println!("Sign in at the admin portal. Rotate this password after the first login.");
    Ok(())
}

/// Fixture e-mails for the four deterministic UAT v2 accounts.
pub const UAT_DATA_LAB_EMAIL: &str = "uat.datalab@pg.dev";
pub const UAT_OPERATOR_EMAIL: &str = "uat.operator@pg.dev";
pub const UAT_VERIFIER_EMAIL: &str = "uat.verifier@pg.dev";
pub const UAT_CASE_B_OWNER_EMAIL: &str = "uat.caseb.owner@uat.local";
/// Canonical Case B AML case id and fallback merchant id used by `seed-uat`.
pub const UAT_CASE_B_CASE_ID: &str = "10be6c18-d37b-747e-8889-000000021565";
pub const UAT_CASE_B_CANONICAL_MERCHANT_ID: &str = "10be6c18-d37b-747e-8889-0000000000e2";
/// Exact effective (sorted) authorities materialized for `uat.datalab@pg.dev`.
pub const UAT_DATA_LAB_AUTHORITIES: [&str; 8] = [
    "attempt:read",
    "case:read",
    "merchant:read",
    "report_engine:run",
    "sandbox:global_reset",
    "sandbox:read",
    "sandbox:secrets",
    "sandbox:write",
];
/// Exact effective (sorted) authorities materialized for `uat.verifier@pg.dev`.
pub const UAT_VERIFIER_AUTHORITIES: [&str; 14] = [
    "aml:read",
    "approval:read",
    "attempt:read",
    "case:read",
    "cashout:read",
    "compliance:read",
    "finance:read",
    "gateway:read",
    "kyb:read",
    "merchant:read",
    "sandbox:read",
    "security:read",
    "settings:read",
    "system:storage:read",
];

/// Process-environment keys read by `admin seed-uat` (never argv and never printed).
pub const SEED_UAT_PASSWORD_ENV_KEYS: [&str; 4] = [
    "UAT_DATA_LAB_PASSWORD",
    "UAT_OPERATOR_PASSWORD",
    "UAT_VERIFIER_PASSWORD",
    "UAT_CASE_B_OWNER_PASSWORD",
];

/// Report of one `admin seed-uat` run: counts/e-mails only, never passwords.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedUatOutcome {
    pub processed_emails: Vec<String>,
    pub case_b_merchant_not_found: bool,
}

/// One deterministic staff fixture account.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SeedUatStaffSpec {
    email: &'static str,
    role: &'static str,
    authorities: Vec<String>,
    is_maker: bool,
    is_checker: bool,
    /// Index into the `[data_lab, operator, verifier, case_b_owner]` password array.
    password_index: usize,
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn seed_uat_staff_account_specs() -> Vec<SeedUatStaffSpec> {
    vec![
        SeedUatStaffSpec {
            email: UAT_OPERATOR_EMAIL,
            role: "OPERATOR",
            authorities: strings(role_authorities("OPERATOR")),
            is_maker: true,
            is_checker: false,
            password_index: 1,
        },
        SeedUatStaffSpec {
            email: UAT_DATA_LAB_EMAIL,
            role: "OPERATOR",
            authorities: strings(&UAT_DATA_LAB_AUTHORITIES),
            is_maker: true,
            is_checker: false,
            password_index: 0,
        },
        SeedUatStaffSpec {
            email: UAT_VERIFIER_EMAIL,
            role: "OPERATOR",
            authorities: strings(&UAT_VERIFIER_AUTHORITIES),
            is_maker: false,
            is_checker: false,
            password_index: 2,
        },
    ]
}

/// Fail closed if a hard-coded fixture authority key is not in the closed admin catalogue.
fn validate_seed_uat_authority_catalogue(keys: &[&str]) -> Result<(), String> {
    let owned = strings(keys);
    let unknown = pg_domain_auth::unknown_admin_authorities(&owned);
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "SEED_UAT_UNKNOWN_AUTHORITY: unknown admin authority key(s): {}",
            unknown.join(", ")
        ))
    }
}

fn validate_seed_uat_definitions() -> Result<(), String> {
    validate_seed_uat_authority_catalogue(role_authorities("OPERATOR"))?;
    validate_seed_uat_authority_catalogue(&UAT_DATA_LAB_AUTHORITIES)?;
    validate_seed_uat_authority_catalogue(&UAT_VERIFIER_AUTHORITIES)?;
    Ok(())
}

/// Derive `(direct, denied)` from a role baseline and the desired effective authority keys.
fn derive_role_overrides(map_keys: &[String], role_keys: &[String]) -> (Vec<String>, Vec<String>) {
    let mut effective: Vec<String> = map_keys.to_vec();
    effective.sort();
    effective.dedup();
    let mut role: Vec<String> = role_keys.to_vec();
    role.sort();
    role.dedup();
    let direct: Vec<String> = effective
        .iter()
        .filter(|key| !role.contains(key))
        .cloned()
        .collect();
    let denied: Vec<String> = role
        .iter()
        .filter(|key| !effective.contains(key))
        .cloned()
        .collect();
    (direct, denied)
}

fn ensure_seed_uat_not_production(
    config: &CoreConfig,
    node_env: Option<&str>,
) -> Result<(), String> {
    if config.deployment_environment.is_production()
        || node_env.is_some_and(|value| value.trim().eq_ignore_ascii_case("production"))
    {
        return Err("SEED_UAT_FORBIDDEN_IN_PRODUCTION".to_owned());
    }
    Ok(())
}

fn required_seed_uat_passwords<F>(mut lookup: F) -> Result<[String; 4], String>
where
    F: FnMut(&str) -> Option<String>,
{
    let mut values: Vec<String> = Vec::with_capacity(4);
    for key in SEED_UAT_PASSWORD_ENV_KEYS {
        match lookup(key).filter(|value| !value.trim().is_empty()) {
            Some(value) => values.push(value),
            None => {
                return Err(format!("missing required environment variable {key}"));
            }
        }
    }
    Ok([
        values[0].clone(),
        values[1].clone(),
        values[2].clone(),
        values[3].clone(),
    ])
}

fn hash_seed_uat_password(password: &str) -> Result<String, String> {
    bcrypt::hash(password, 12).map_err(|error| format!("password hashing failed: {error}"))
}

/// Resolve the Case B merchant bound to the seeded merchant owner.
///
/// Uses the AML case/attempt join when the case row exists; only when that case row is absent
/// does it fall back to the canonical seed merchant UUID. The resolved merchant must exist.
async fn resolve_case_b_merchant_id(
    connection: &mut sqlx::PgConnection,
) -> Result<Option<Uuid>, String> {
    let case_merchant: Option<Uuid> = sqlx::query_scalar(
        "SELECT pa.merchant_id FROM aml_cases c JOIN payment_attempts pa ON pa.id::text = c.subject_id WHERE c.id = '10be6c18-d37b-747e-8889-000000021565' AND c.subject_type = 'PAYMENT_ATTEMPT'",
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| error.to_string())?;
    let candidate = match case_merchant {
        Some(merchant_id) => merchant_id,
        None => {
            let case_exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM aml_cases WHERE id = '10be6c18-d37b-747e-8889-000000021565')",
            )
            .fetch_one(&mut *connection)
            .await
            .map_err(|error| error.to_string())?;
            if case_exists {
                return Ok(None);
            }
            Uuid::parse_str(UAT_CASE_B_CANONICAL_MERCHANT_ID).map_err(|error| error.to_string())?
        }
    };
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM merchants WHERE id = $1)")
        .bind(candidate)
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| error.to_string())?;
    Ok(exists.then_some(candidate))
}

/// Seed the UAT fixture accounts from already-resolved passwords.
///
/// Password order: data lab, operator, verifier, Case B owner. Performs one transaction and
/// prints nothing (used by `run_seed_uat` and the database tests).
pub async fn run_seed_uat_with_passwords(
    pool: &PgPool,
    config: &CoreConfig,
    passwords: &[&str; 4],
) -> Result<SeedUatOutcome, String> {
    let node_env = std::env::var("NODE_ENV").ok();
    ensure_seed_uat_not_production(config, node_env.as_deref())?;
    validate_seed_uat_definitions()?;
    let password_hashes = [
        hash_seed_uat_password(passwords[0])?,
        hash_seed_uat_password(passwords[1])?,
        hash_seed_uat_password(passwords[2])?,
        hash_seed_uat_password(passwords[3])?,
    ];
    let specs = seed_uat_staff_account_specs();
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;
    let mut processed_emails = Vec::new();
    for spec in &specs {
        let authorities = json!(spec.authorities);
        upsert_user(
            &mut tx,
            spec.email,
            spec.role,
            &password_hashes[spec.password_index],
            &authorities,
            spec.is_maker,
            spec.is_checker,
            false,
            None,
            json!([]),
        )
        .await?;
        processed_emails.push(spec.email.to_owned());
    }
    let mut case_b_merchant_not_found = true;
    if let Some(merchant_id) = resolve_case_b_merchant_id(&mut tx).await? {
        let authorities = json!(merchant_all_authorities());
        upsert_user(
            &mut tx,
            UAT_CASE_B_OWNER_EMAIL,
            "MERCHANT_ADMIN",
            &password_hashes[3],
            &authorities,
            false,
            false,
            false,
            Some(merchant_id),
            json!([]),
        )
        .await?;
        processed_emails.push(UAT_CASE_B_OWNER_EMAIL.to_owned());
        case_b_merchant_not_found = false;
    }
    tx.commit().await.map_err(|error| error.to_string())?;
    Ok(SeedUatOutcome {
        processed_emails,
        case_b_merchant_not_found,
    })
}

/// Execute `core-rs admin seed-uat` reading the four passwords from process env only.
///
/// Reports only counts/e-mails (never passwords); prints `CASE_B_MERCHANT_NOT_FOUND` and exits
/// successfully when the Case B merchant has not been seeded yet.
pub async fn run_seed_uat(pool: &PgPool, config: &CoreConfig) -> Result<SeedUatOutcome, String> {
    let node_env = std::env::var("NODE_ENV").ok();
    ensure_seed_uat_not_production(config, node_env.as_deref())?;
    let values = required_seed_uat_passwords(|key| std::env::var(key).ok())?;
    let passwords: [&str; 4] = [
        values[0].as_str(),
        values[1].as_str(),
        values[2].as_str(),
        values[3].as_str(),
    ];
    let outcome = run_seed_uat_with_passwords(pool, config, &passwords).await?;
    if outcome.case_b_merchant_not_found {
        println!("CASE_B_MERCHANT_NOT_FOUND");
    }
    println!(
        "seed-uat: {} accounts active: {}",
        outcome.processed_emails.len(),
        outcome.processed_emails.join(", ")
    );
    Ok(outcome)
}

/// Execute `admin dev-users`.
pub async fn run_dev_users(
    pool: &PgPool,
    args: &DevUsersArgs,
    password: Option<String>,
) -> Result<(), String> {
    let plan = parse_dev_users(args, password)?;
    if let Some(error) = dev_users_guard(
        std::env::var("NODE_ENV").ok().as_deref(),
        args.allow_production,
    ) {
        return Err(error);
    }
    let hash = bcrypt::hash(&plan.password, 12)
        .map_err(|error| format!("password hashing failed: {error}"))?;
    let all_admin = json!(admin_all_authorities());
    let all_merchant = json!(merchant_all_authorities());
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;

    let admin_id = upsert_user(
        &mut tx,
        &plan.admin_email,
        "COMPLIANCE",
        &hash,
        &all_admin,
        true,
        true,
        false,
        None,
        json!([]),
    )
    .await?;
    let checker_id = upsert_user(
        &mut tx,
        &plan.checker_email,
        "MLRO",
        &hash,
        &all_admin,
        true,
        true,
        false,
        None,
        json!([]),
    )
    .await?;

    for email in &plan.extra_admin_emails {
        upsert_user(
            &mut tx,
            email,
            "GATEWAY_ADMIN",
            &hash,
            &all_admin,
            true,
            true,
            false,
            None,
            json!([]),
        )
        .await?;
    }

    let merchant_id: Uuid = match sqlx::query_scalar(
        "SELECT id FROM merchants WHERE contact_email = $1 ORDER BY created_at ASC LIMIT 1",
    )
    .bind(&plan.merchant_email)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| error.to_string())?
    {
        Some(id) => {
            sqlx::query(
                "UPDATE merchants SET legal_name = $2, trade_name = $2, status = 'ACTIVE'::\"MerchantStatus\",
                        kyb_status = 'VERIFIED'::\"KybStatus\", risk_tier = 'LOW'::\"RiskTier\",
                        onboarding_channel = 'DEVELOPMENT', country = 'LY', contact_email = $3,
                        contact_phone = '+218910000000', activated_at = now(), negative_balance_ceiling = 0,
                        updated_at = now()
                  WHERE id = $1",
            )
            .bind(id)
            .bind(&plan.merchant_name)
            .bind(&plan.merchant_email)
            .execute(&mut *tx)
            .await
            .map_err(|error| error.to_string())?;
            id
        }
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO merchants (id, created_at, updated_at, legal_name, trade_name, status,
                                        kyb_status, risk_tier, onboarding_channel, country,
                                        contact_email, contact_phone, activated_at,
                                        negative_balance_ceiling)
                 VALUES ($1, now(), now(), $2, $2, 'ACTIVE'::\"MerchantStatus\",
                         'VERIFIED'::\"KybStatus\", 'LOW'::\"RiskTier\", 'DEVELOPMENT', 'LY', $3,
                         '+218910000000', now(), 0)",
            )
            .bind(id)
            .bind(&plan.merchant_name)
            .bind(&plan.merchant_email)
            .execute(&mut *tx)
            .await
            .map_err(|error| error.to_string())?;
            id
        }
    };

    let gl_account_id: Uuid = match sqlx::query_scalar(
        "SELECT id FROM gl_accounts WHERE account_type = 'MERCHANT_WALLET'::\"GlAccountType\"
           AND owner_id = $1 AND currency = 'LYD' ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id.to_string())
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| error.to_string())?
    {
        Some(id) => id,
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
                 VALUES ($1, now(), now(), 'MERCHANT_WALLET'::\"GlAccountType\", $2, 'LYD', 64)",
            )
            .bind(id)
            .bind(merchant_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|error| error.to_string())?;
            id
        }
    };

    let wallet_id: Uuid = match sqlx::query_scalar(
        "SELECT id FROM wallets WHERE merchant_id = $1 AND currency = 'LYD' ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| error.to_string())?
    {
        Some(id) => {
            sqlx::query("UPDATE wallets SET gl_account_id = $2, status = 'ACTIVE'::\"WalletStatus\", updated_at = now() WHERE id = $1")
                .bind(id)
                .bind(gl_account_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| error.to_string())?;
            id
        }
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO wallets (id, created_at, updated_at, merchant_id, gl_account_id, currency, status)
                 VALUES ($1, now(), now(), $2, $3, 'LYD', 'ACTIVE'::\"WalletStatus\")",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(gl_account_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| error.to_string())?;
            id
        }
    };

    let application_id: Uuid = match sqlx::query_scalar(
        "SELECT id FROM applications WHERE merchant_id = $1 AND name = 'Development Store'
           ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| error.to_string())?
    {
        Some(id) => {
            sqlx::query("UPDATE applications SET assigned_wallet_id = $2, status = 'ACTIVE'::\"ApplicationStatus\", updated_at = now() WHERE id = $1")
                .bind(id)
                .bind(wallet_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| error.to_string())?;
            id
        }
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO applications (id, created_at, updated_at, merchant_id, name,
                                           expected_monthly_volume, assigned_wallet_id, status)
                 VALUES ($1, now(), now(), $2, 'Development Store', 0, $3, 'ACTIVE'::\"ApplicationStatus\")",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(wallet_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| error.to_string())?;
            id
        }
    };

    let unscoped = std::env::var("DEV_MERCHANT_UNSCOPED")
        .ok()
        .is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let scopes = if unscoped {
        json!([])
    } else {
        json!([application_id.to_string()])
    };
    let merchant_user_id = upsert_user(
        &mut tx,
        &plan.merchant_email,
        "MERCHANT_ADMIN",
        &hash,
        &all_merchant,
        true,
        false,
        false,
        Some(merchant_id),
        scopes,
    )
    .await?;

    tx.commit().await.map_err(|error| error.to_string())?;
    println!(
        "Dev admin maker:   {} (COMPLIANCE, all authorities, MFA off)",
        plan.admin_email
    );
    println!(
        "Dev admin checker: {} (MLRO, all authorities, MFA off)",
        plan.checker_email
    );
    for email in &plan.extra_admin_emails {
        println!("Dev admin (extra): {email} (GATEWAY_ADMIN, all authorities, MFA off)");
    }
    println!(
        "Dev merchant user: {} (MERCHANT_ADMIN, merchant {merchant_id})",
        plan.merchant_email
    );
    println!(
        "Dev merchant:      {} (wallet {wallet_id}, application {application_id})",
        plan.merchant_name
    );
    if std::env::var("NODE_ENV").ok().as_deref() == Some("production") {
        println!("WARNING: production opt-in was used. Remove these accounts before a real production launch.");
    }
    println!("Sign in to the admin and merchant portals with the emails above and the supplied password.");
    let _ = (admin_id, checker_id, merchant_user_id);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
/// Keep the two access layers in step for accounts provisioned by the CLI. Without this, a staff
/// account created after the access-role migration would carry a legacy `authorities_map` with no
/// `user_access_roles` row, so later role edits would silently miss it.
async fn sync_user_access_roles(
    connection: &mut sqlx::PgConnection,
    user_id: Uuid,
    role: &str,
    authorities: &Value,
) -> Result<(), String> {
    let system_role: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM access_roles WHERE is_system AND slug = lower($1)")
            .bind(role)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|error| error.to_string())?;
    let Some(role_id) = system_role else {
        return Ok(());
    };
    let mut map_keys: Vec<String> = match authorities {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Value::Object(entries) => entries
            .iter()
            .filter(|(_, enabled)| enabled.as_bool() == Some(true))
            .map(|(key, _)| key.clone())
            .collect(),
        _ => Vec::new(),
    };
    map_keys.sort();
    map_keys.dedup();
    let role_keys: Vec<String> = sqlx::query_scalar(
        "SELECT authority_key FROM access_role_authorities WHERE role_id = $1::uuid ORDER BY authority_key",
    )
    .bind(role_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| error.to_string())?;
    let (direct, denied) = derive_role_overrides(&map_keys, &role_keys);
    map_keys.sort();
    map_keys.dedup();
    sqlx::query("DELETE FROM user_access_roles WHERE user_id = $1::uuid")
        .bind(user_id)
        .execute(&mut *connection)
        .await
        .map_err(|error| error.to_string())?;
    sqlx::query(
        "INSERT INTO user_access_roles (user_id, role_id, assigned_at)
         VALUES ($1::uuid, $2::uuid, now()) ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(role_id)
    .execute(&mut *connection)
    .await
    .map_err(|error| error.to_string())?;
    sqlx::query(
        "UPDATE users
            SET direct_authorities = $2::jsonb, denied_authorities = $3::jsonb,
                authorities_map = $4::jsonb, updated_at = now()
          WHERE id = $1::uuid",
    )
    .bind(user_id)
    .bind(json!(direct))
    .bind(json!(denied))
    .bind(json!(map_keys))
    .execute(&mut *connection)
    .await
    .map_err(|error| error.to_string())?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upsert_user(
    connection: &mut sqlx::PgConnection,
    email: &str,
    role: &str,
    password_hash: &str,
    authorities: &Value,
    is_maker: bool,
    is_checker: bool,
    mfa_required: bool,
    merchant_id: Option<Uuid>,
    app_scope_ids: Value,
) -> Result<Uuid, String> {
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(id) = existing {
        sqlx::query(
            "UPDATE users SET password_hash = $2, role = $3::\"UserRole\", authorities_map = $4::jsonb,
                    is_maker = $5, is_checker = $6, mfa_required = $7, mfa_secret_ciphertext = NULL,
                    status = 'ACTIVE'::\"UserStatus\", merchant_id = $8, app_scope_ids = $9::jsonb,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(password_hash)
        .bind(role)
        .bind(authorities)
        .bind(is_maker)
        .bind(is_checker)
        .bind(mfa_required)
        .bind(merchant_id)
        .bind(app_scope_ids)
        .execute(&mut *connection)
        .await
        .map_err(|error| error.to_string())?;
        if merchant_id.is_none() {
            sync_user_access_roles(connection, id, role, authorities).await?;
        } else {
            sqlx::query(
                "UPDATE users SET direct_authorities = '[]'::jsonb, denied_authorities = '[]'::jsonb WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *connection)
            .await
            .map_err(|error| error.to_string())?;
        }
        return Ok(id);
    }
    let id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO users (id, created_at, updated_at, email, password_hash, role, authorities_map,
                            is_maker, is_checker, mfa_required, status, merchant_id, app_scope_ids)
         VALUES ($1, now(), now(), $2, $3, $4::\"UserRole\", $5::jsonb, $6, $7, $8,
                 'ACTIVE'::\"UserStatus\", $9, $10::jsonb)",
    )
    .bind(id)
    .bind(email)
    .bind(password_hash)
    .bind(role)
    .bind(authorities)
    .bind(is_maker)
    .bind(is_checker)
    .bind(mfa_required)
    .bind(merchant_id)
    .bind(app_scope_ids)
    .execute(&mut *connection)
    .await
    .map_err(|error| error.to_string())?;
    if merchant_id.is_none() {
        sync_user_access_roles(connection, id, role, authorities).await?;
    }
    Ok(id)
}

/// `ADMIN_ALL_AUTHORITIES` (`devUsersPlan.ts:27`).
#[must_use]
pub fn admin_all_authorities() -> Vec<&'static str> {
    vec![
        "*",
        "aml:read",
        "aml:release",
        "aml:review",
        "aml:write",
        "aml.read_confidential",
        "approval:check",
        "approval:read",
        "approval:write",
        "attempt:inquire",
        "attempt:read",
        "case:read",
        "case:write",
        "cashout:read",
        "cashout:review",
        "commission:read",
        "commission:write",
        "compliance:read",
        "compliance:write",
        "credential:read",
        "credential:write",
        "dispute:read",
        "dispute:write",
        "finance:read",
        "finance:write",
        "gateway:read",
        "gateway:test",
        "gateway:write",
        "kyb:read",
        "kyb:write",
        "merchant:read",
        "merchant:write",
        "operator:read",
        "operator:write",
        "reconciliation:read",
        "reconciliation:write",
        "report:approve",
        "report:review",
        "report_engine:author",
        "report_engine:run",
        "role:assign",
        "role:read",
        "role:write",
        "security:read",
        "security:write",
        "system:storage:read",
        "system:storage:admin",
        "system:storage:legal-hold",
        "settings:read",
        "settings:write",
        "user:read",
        "user:write",
        "velocity:read",
        "velocity:write",
    ]
}

/// `MERCHANT_ALL_AUTHORITIES` (`devUsersPlan.ts:80`).
#[must_use]
pub fn merchant_all_authorities() -> Vec<&'static str> {
    vec![
        "*",
        "link:write",
        "merchant:read",
        "merchant:write",
        "payment:read",
    ]
}

/// Read the admin password from the environment (never argv).
#[must_use]
pub fn admin_password_from_env() -> Option<String> {
    std::env::var("ADMIN_PASSWORD").ok()
}

/// Read the development password from the environment.
#[must_use]
pub fn dev_password_from_env() -> Option<String> {
    std::env::var("DEV_PASSWORD").ok()
}

/// Log one CLI line without leaking the password.
pub fn print_start(action: &str) {
    println!("{action} at {}", Utc::now().to_rfc3339());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_args() -> CreateAdminArgs {
        CreateAdminArgs {
            email: Some("admin@example.com".to_owned()),
            phone: None,
            role: Some("FINANCE".to_owned()),
            no_mfa: true,
        }
    }

    #[test]
    fn password_policy_matches_ts() {
        assert!(validate_password("short").is_some());
        assert!(validate_password("alllowercase123").is_some());
        assert!(validate_password("NoDigitsHere!").is_some());
        assert!(validate_password("ValidPassword123").is_none());
    }

    #[test]
    fn create_admin_plan_parses_env_role_and_mfa() {
        let plan =
            parse_create_admin(&create_args(), Some("ValidPassword123".to_owned())).expect("plan");
        assert_eq!(plan.role, "FINANCE");
        assert!(!plan.mfa_required);
        assert!(plan.role_provided);
        assert_eq!(plan.email, "admin@example.com");
    }

    #[test]
    fn role_catalogue_round_trips() {
        for role in ADMIN_ROLES {
            assert!(!role_authorities(role).is_empty(), "{role}");
        }
    }

    #[test]
    fn dev_users_refuse_production_without_opt_in() {
        assert!(dev_users_guard(Some("production"), false).is_some());
        assert!(dev_users_guard(Some("production"), true).is_none());
        assert!(dev_users_guard(None, false).is_none());
    }

    #[test]
    fn dev_user_emails_must_be_distinct() {
        let args = DevUsersArgs {
            password: None,
            admin_email: Some("same@example.com".to_owned()),
            checker_email: Some("same@example.com".to_owned()),
            merchant_email: Some("merchant@example.com".to_owned()),
            merchant_name: None,
            extra_admin_emails: Vec::new(),
            allow_production: false,
        };
        assert!(parse_dev_users(&args, Some("ValidPassword123".to_owned())).is_err());
    }

    #[test]
    fn extra_admins_are_normalised_deduplicated_and_never_the_merchant() {
        let mut args = DevUsersArgs {
            password: None,
            admin_email: None,
            checker_email: None,
            merchant_email: None,
            merchant_name: None,
            extra_admin_emails: vec![
                " Alaa@PG.dev ".to_owned(),
                "alaa@pg.dev".to_owned(),
                "dev-admin@payment-gateway.local".to_owned(),
                String::new(),
                "salem@pg.dev".to_owned(),
            ],
            allow_production: false,
        };
        let plan = parse_dev_users(&args, Some("ValidPassword123-Aa1".to_owned())).expect("plan");
        assert_eq!(plan.extra_admin_emails, vec!["alaa@pg.dev", "salem@pg.dev"]);
        args.extra_admin_emails = vec!["dev-merchant@payment-gateway.local".to_owned()];
        assert!(parse_dev_users(&args, Some("ValidPassword123-Aa1".to_owned())).is_err());
        args.extra_admin_emails = vec!["not-an-email".to_owned()];
        assert!(parse_dev_users(&args, Some("ValidPassword123-Aa1".to_owned())).is_err());
    }

    #[test]
    fn seed_uat_missing_env_names_only_the_missing_key() {
        let present = [
            ("UAT_DATA_LAB_PASSWORD", "dummy-data-lab-value"),
            ("UAT_OPERATOR_PASSWORD", "dummy-operator-value"),
            ("UAT_VERIFIER_PASSWORD", "dummy-verifier-value"),
        ];
        for missing in SEED_UAT_PASSWORD_ENV_KEYS {
            let error = required_seed_uat_passwords(|key| {
                if key == missing {
                    return None;
                }
                present
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| (*value).to_owned())
            })
            .expect_err("missing env key must fail");
            assert!(error.contains(missing), "{error}");
            for (_, value) in present {
                assert!(!error.contains(value), "secret leaked in error: {error}");
            }
        }
        let values = required_seed_uat_passwords(|key| {
            SEED_UAT_PASSWORD_ENV_KEYS
                .iter()
                .position(|name| *name == key)
                .map(|index| format!("value-number-{index}"))
        })
        .expect("all four keys present");
        assert_eq!(
            values,
            [
                "value-number-0".to_owned(),
                "value-number-1".to_owned(),
                "value-number-2".to_owned(),
                "value-number-3".to_owned(),
            ]
        );
        // Whitespace-only values count as missing and are still reported by key only.
        let error = required_seed_uat_passwords(|key| {
            if key == "UAT_CASE_B_OWNER_PASSWORD" {
                Some("   ".to_owned())
            } else {
                Some("dummy".to_owned())
            }
        })
        .expect_err("blank value must not be accepted");
        assert!(error.contains("UAT_CASE_B_OWNER_PASSWORD"), "{error}");
        assert!(!error.contains("dummy"), "{error}");
    }

    #[test]
    fn seed_uat_refuses_production_configuration_or_node_env() {
        let config = CoreConfig::for_tests(
            "postgresql://postgres@127.0.0.1:1/unused",
            "test-master-key",
        );
        assert!(ensure_seed_uat_not_production(&config, None).is_ok());
        assert!(ensure_seed_uat_not_production(&config, Some("development")).is_ok());
        assert_eq!(
            ensure_seed_uat_not_production(&config, Some("production")).expect_err("node env"),
            "SEED_UAT_FORBIDDEN_IN_PRODUCTION"
        );
        let mut prod = config;
        prod.deployment_environment = pg_provider_policy::DeploymentEnvironment::Production;
        assert_eq!(
            ensure_seed_uat_not_production(&prod, None).expect_err("config env"),
            "SEED_UAT_FORBIDDEN_IN_PRODUCTION"
        );
    }

    #[tokio::test]
    async fn seed_uat_production_refusal_happens_before_any_database_access() {
        let lazy = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let mut config = CoreConfig::for_tests(
            "postgresql://postgres@127.0.0.1:1/unreachable",
            "test-master-key",
        );
        config.deployment_environment = pg_provider_policy::DeploymentEnvironment::Production;
        let error = run_seed_uat_with_passwords(
            &lazy,
            &config,
            &["dummy-1", "dummy-2", "dummy-3", "dummy-4"],
        )
        .await
        .expect_err("must refuse before touching the pool");
        assert_eq!(error, "SEED_UAT_FORBIDDEN_IN_PRODUCTION");
    }

    #[test]
    fn seed_uat_authority_sets_match_catalogue_and_derive_overrides() {
        assert!(validate_seed_uat_definitions().is_ok());
        let unknown = validate_seed_uat_authority_catalogue(&["attempt:read", "not:a:real:key"])
            .expect_err("unknown key must fail loudly");
        assert!(unknown.contains("not:a:real:key"), "{unknown}");

        let specs = seed_uat_staff_account_specs();
        let operator = specs
            .iter()
            .find(|spec| spec.email == UAT_OPERATOR_EMAIL)
            .expect("operator");
        let datalab = specs
            .iter()
            .find(|spec| spec.email == UAT_DATA_LAB_EMAIL)
            .expect("datalab");
        let verifier = specs
            .iter()
            .find(|spec| spec.email == UAT_VERIFIER_EMAIL)
            .expect("verifier");
        assert!(operator.is_maker && !operator.is_checker);
        assert!(datalab.is_maker && !datalab.is_checker);
        assert!(!verifier.is_maker && !verifier.is_checker);

        let mut operator_keys = operator.authorities.clone();
        operator_keys.sort();
        assert_eq!(
            operator_keys,
            vec![
                "attempt:inquire",
                "attempt:read",
                "case:read",
                "case:write",
                "kyb:read",
                "kyb:write",
                "merchant:read",
                "report_engine:run",
            ]
        );

        let mut datalab_keys = datalab.authorities.clone();
        datalab_keys.sort();
        assert_eq!(
            datalab_keys,
            vec![
                "attempt:read",
                "case:read",
                "merchant:read",
                "report_engine:run",
                "sandbox:global_reset",
                "sandbox:read",
                "sandbox:secrets",
                "sandbox:write",
            ]
        );
        let role_keys = strings(role_authorities("OPERATOR"));
        let (direct, denied) = derive_role_overrides(&datalab.authorities, &role_keys);
        assert_eq!(
            direct,
            vec![
                "sandbox:global_reset",
                "sandbox:read",
                "sandbox:secrets",
                "sandbox:write",
            ]
        );
        assert_eq!(
            denied,
            vec!["attempt:inquire", "case:write", "kyb:read", "kyb:write"]
        );

        let mut verifier_keys = verifier.authorities.clone();
        verifier_keys.sort();
        assert_eq!(
            verifier_keys,
            vec![
                "aml:read",
                "approval:read",
                "attempt:read",
                "case:read",
                "cashout:read",
                "compliance:read",
                "finance:read",
                "gateway:read",
                "kyb:read",
                "merchant:read",
                "sandbox:read",
                "security:read",
                "settings:read",
                "system:storage:read",
            ]
        );
        assert!(!verifier_keys.iter().any(|key| matches!(
            key.as_str(),
            "*" | "aml:write"
                | "aml.read_confidential"
                | "approval:check"
                | "cashout:review"
                | "sandbox:write"
                | "system:read"
                | "ops:read"
                | "security:storage:read"
        )));
        let (verifier_direct, verifier_denied) =
            derive_role_overrides(&verifier.authorities, &role_keys);
        assert_eq!(
            verifier_direct,
            vec![
                "aml:read",
                "approval:read",
                "cashout:read",
                "compliance:read",
                "finance:read",
                "gateway:read",
                "sandbox:read",
                "security:read",
                "settings:read",
                "system:storage:read",
            ]
        );
        assert_eq!(
            verifier_denied,
            vec![
                "attempt:inquire",
                "case:write",
                "kyb:write",
                "report_engine:run"
            ]
        );
        assert!(pg_domain_auth::unknown_admin_authorities(&verifier_keys).is_empty());
    }

    #[test]
    fn seed_uat_account_specs_are_deterministic_for_idempotent_reruns() {
        let first = seed_uat_staff_account_specs();
        let second = seed_uat_staff_account_specs();
        assert_eq!(first, second);
        assert_eq!(first.len(), 3);
        assert_eq!(UAT_CASE_B_OWNER_EMAIL, "uat.caseb.owner@uat.local");
        assert_eq!(UAT_CASE_B_CASE_ID, "10be6c18-d37b-747e-8889-000000021565");
        assert_eq!(
            UAT_CASE_B_CANONICAL_MERCHANT_ID,
            "10be6c18-d37b-747e-8889-0000000000e2"
        );
        assert_eq!(
            first.iter().map(|spec| spec.email).collect::<Vec<_>>(),
            vec![UAT_OPERATOR_EMAIL, UAT_DATA_LAB_EMAIL, UAT_VERIFIER_EMAIL]
        );
        let _default_args = SeedUatArgs::default();
    }
}
