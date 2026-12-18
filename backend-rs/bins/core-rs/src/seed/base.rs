//! The platform base seed.
//!
//! Port of `core-back/prisma/seed.ts` (plus `seedGlAccounts.ts` and `seedGuides.ts`). The order is
//! the TypeScript order because later steps depend on earlier rows:
//!
//! 1. schema version check;
//! 2. platform-setting defaults (decision register + runtime switches);
//! 3. system GL accounts for LYD/USD/EUR;
//! 4. the seven named administrator baselines (`INVITED`, no password, MFA required);
//! 5. the default bilingual report chrome (attributed to `security-admin@…`);
//! 6. the product notification templates;
//! 7. the platform commission profile;
//! 8. the code-owned authentication templates;
//! 9. the provisional regulatory reporting rule;
//! 10. the checkout support configuration and the per-rail help guides;
//! 11. the chrome-default reconciliation.
//!
//! The base seed intentionally seeds no provider integrations or credentials: emulated Sandbox
//! integrations for all provider families are provisioned by `seed sandbox-providers`
//! ([`crate::seed::sandbox_providers`]) and official integrations are created through the normal
//! admin integration flow.
//!
//! Every step is idempotent: a second run refreshes the same rows through the same unique keys and
//! creates nothing new (the DB-gated test in `tests/seed_base_db.rs` proves it on a fresh schema).

#![forbid(unsafe_code)]

use std::collections::HashSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use pg_types::generated::enums;

use crate::seed::blueprints::BlueprintCounts;
use crate::seed::chrome;
use crate::seed::data;
use crate::seed::fake_rails::{FakeRailsSeedOptions, FakeRailsSeedSummary};
use crate::seed::platform_settings;
use crate::seed::{ensure_schema_version, SeedError};

/// `SUPPORTED_CURRENCIES` (`prisma/seedGlAccounts.ts`).
pub const SUPPORTED_CURRENCIES: [&str; 3] = ["LYD", "USD", "EUR"];

/// `DEFAULT_CURRENCY`.
pub const DEFAULT_CURRENCY: &str = "LYD";

/// `GL_ACCOUNT_SHARD_COUNT`.
pub const GL_ACCOUNT_SHARD_COUNT: i16 = 16;

/// `HOT_SYSTEM_SHARD_WIDTH` (decision D6).
pub const HOT_SYSTEM_SHARD_WIDTH: i16 = 128;

/// `MERCHANT_WALLET_SHARD_WIDTH`: newly provisioned merchant wallets start with 64 credit shards
/// (debits remain pinned to shard 0 in `pg-ledger`, matching R6 migration widening).
pub const MERCHANT_WALLET_SHARD_WIDTH: i16 = 64;

/// `CURRENCY_SCOPED_GL_ACCOUNT_TYPES` in the TypeScript order.
pub const CURRENCY_SCOPED_GL_ACCOUNT_TYPES: [enums::GlAccountType; 11] = [
    enums::GlAccountType::Treasury,
    enums::GlAccountType::GatewayClearing,
    enums::GlAccountType::MerchantWallet,
    enums::GlAccountType::PlatformIncome,
    enums::GlAccountType::ProviderFeeExpense,
    enums::GlAccountType::GatewayFeeExpense,
    enums::GlAccountType::GatewayFeeAccrual,
    enums::GlAccountType::CommissionReceivable,
    enums::GlAccountType::AmlHold,
    enums::GlAccountType::ChargebackReserve,
    enums::GlAccountType::Suspense,
];

/// `systemGlAccountSeedKey`: the historical LYD key has no currency suffix.
#[must_use]
pub fn system_gl_account_seed_key(account_type: &str, currency: &str) -> String {
    if currency == DEFAULT_CURRENCY {
        format!("system:{account_type}")
    } else {
        format!("system:{account_type}:{currency}")
    }
}

/// `seededShardWidth`: hot system accounts 128, wallets 64, every other account 16.
#[must_use]
pub fn seeded_shard_width(account_type: &str) -> i16 {
    match account_type {
        "MERCHANT_WALLET" => MERCHANT_WALLET_SHARD_WIDTH,
        "TREASURY"
        | "GATEWAY_CLEARING"
        | "PLATFORM_INCOME"
        | "GATEWAY_FEE_EXPENSE"
        | "GATEWAY_FEE_ACCRUAL"
        | "PROVIDER_FEE_EXPENSE" => HOT_SYSTEM_SHARD_WIDTH,
        _ => GL_ACCOUNT_SHARD_COUNT,
    }
}

/// Options for [`seed_base`].
#[derive(Debug, Clone)]
pub struct SeedOptions {
    /// Store derived demo secrets as plain `isSecret: false` entries instead of Vault ciphertext.
    /// Local development/test only (a production seed must seal secrets). Applies to the optional
    /// Fake Rails step.
    pub plaintext: bool,
    /// Deprecated no-op: the base seed never creates provider integrations. Emulated Sandbox
    /// providers are provisioned by `seed sandbox-providers`.
    pub blueprints: bool,
    /// Seed the checkout support configuration and the per-rail help guides (`seedGuides.ts`).
    pub guides: bool,
    /// Seed the default report chrome (`seedDefaultChromeSpecs.ts`).
    pub chrome: bool,
    /// Run `reconcileReportChromeDefaults()` after seeding (the startup call).
    pub reconcile_chrome: bool,
    /// Deprecated: passing this is refused. Use `seed sandbox-providers` with
    /// [`crate::seed::sandbox_providers::SandboxProviderSeedOptions`] instead.
    pub fake_rails: Option<FakeRailsSeedOptions>,
}

impl Default for SeedOptions {
    fn default() -> Self {
        Self {
            plaintext: false,
            // Base seeding is safe for Live and Sandbox: it seeds reference/template data only.
            // Provider integrations are provisioned explicitly (`seed sandbox-providers` on the
            // Sandbox DB or the normal admin integration flow), never as a side effect of base.
            blueprints: false,
            guides: true,
            chrome: true,
            reconcile_chrome: true,
            fake_rails: None,
        }
    }
}

/// A redacted summary of one base seed run. Counts are rows ensured (created or refreshed); the
/// `*_created` fields count only new rows, matching what the TypeScript seeder prints.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeedSummary {
    pub platform_settings: u64,
    pub gl_accounts: u64,
    pub gl_account_shards_created: u64,
    pub admin_users: u64,
    pub chrome_specs: u64,
    pub notification_templates: u64,
    pub communication_templates_created: u64,
    pub commission_profiles: u64,
    pub blueprints: BlueprintCounts,
    pub credential_sets_created: u64,
    pub reporting_rules_created: u64,
    pub checkout_support_config: bool,
    pub rail_help_guides: u64,
    pub reconciled_chrome_defaults: u64,
    pub fake_rails: Option<FakeRailsSeedSummary>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminUserSeed {
    email: String,
    role: String,
    authorities: Vec<String>,
    is_maker: bool,
    is_checker: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateText {
    subject: String,
    body: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotificationTemplateSeed {
    code: String,
    confidentiality_class: String,
    #[serde(default)]
    channel: Option<String>,
    ar: TemplateText,
    en: TemplateText,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReportingRuleSeed {
    report_type: String,
    threshold_amount: String,
    window_seconds: i32,
    source_reference: String,
    status: String,
    required_output_formats: Vec<String>,
    primary_output_format: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GuidesSeed {
    support_config: Value,
    rail_help_guides: std::collections::BTreeMap<String, Value>,
}

fn load_admin_users() -> Result<Vec<AdminUserSeed>, SeedError> {
    serde_json::from_str(data::ADMIN_USERS)
        .map_err(|error| SeedError::Data(format!("seed data/admin-users.json: {error}")))
}

fn load_notification_templates() -> Result<Vec<NotificationTemplateSeed>, SeedError> {
    serde_json::from_str(data::NOTIFICATION_TEMPLATES)
        .map_err(|error| SeedError::Data(format!("seed data/notification-templates.json: {error}")))
}

fn load_reporting_rules() -> Result<Vec<ReportingRuleSeed>, SeedError> {
    serde_json::from_str(data::REPORTING_RULES)
        .map_err(|error| SeedError::Data(format!("seed data/reporting-rules.json: {error}")))
}

fn load_guides() -> Result<GuidesSeed, SeedError> {
    serde_json::from_str(data::GUIDES)
        .map_err(|error| SeedError::Data(format!("seed data/guides.json: {error}")))
}

fn seeded_effective_from() -> Result<chrono::NaiveDateTime, SeedError> {
    NaiveDate::from_ymd_opt(2026, 1, 1)
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .ok_or_else(|| SeedError::Data("invalid seeded timestamp".to_owned()))
}

fn parse_decimal(value: &str) -> Result<Decimal, SeedError> {
    use std::str::FromStr;
    Decimal::from_str(value)
        .map_err(|_| SeedError::Data(format!("invalid decimal in seed data: {value}")))
}

async fn seed_platform_settings(pool: &PgPool, summary: &mut SeedSummary) -> Result<(), SeedError> {
    let settings = platform_settings::load()?;
    let effective = seeded_effective_from()?;
    for setting in &settings {
        let value = serde_json::to_string(&setting.value_json)
            .map_err(|error| SeedError::Data(format!("platform setting value: {error}")))?;
        sqlx::query(
            r#"INSERT INTO platform_settings
                 (id, updated_at, key, scope, value_json, version, effective_from)
               VALUES ($1, now(), $2, 'PLATFORM', $3::jsonb, 1, $4)
               ON CONFLICT (key, scope, version) DO NOTHING"#,
        )
        .bind(Uuid::now_v7())
        .bind(&setting.key)
        .bind(value)
        .bind(effective)
        .execute(pool)
        .await?;
        summary.platform_settings += 1;
    }
    Ok(())
}

async fn seed_gl_accounts(pool: &PgPool, summary: &mut SeedSummary) -> Result<(), SeedError> {
    for account_type in CURRENCY_SCOPED_GL_ACCOUNT_TYPES {
        let type_name = account_type.as_str();
        for currency in SUPPORTED_CURRENCIES {
            let seed_key = system_gl_account_seed_key(type_name, currency);
            let width = seeded_shard_width(type_name);
            sqlx::query(
                r#"INSERT INTO gl_accounts
                     (id, updated_at, account_type, currency, shard_count, seed_key)
                   VALUES ($1, now(), $2::"GlAccountType", $3, $4, $5)
                   ON CONFLICT (seed_key) DO NOTHING"#,
            )
            .bind(Uuid::now_v7())
            .bind(type_name)
            .bind(currency)
            .bind(width)
            .bind(&seed_key)
            .execute(pool)
            .await?;
            // Widen an existing seeded account that is narrower than its provisioning width;
            // never narrow (history keeps its shard).
            sqlx::query(
                "UPDATE gl_accounts SET shard_count = $2, shard_scaled_at = now(), updated_at = now() \
                 WHERE seed_key = $1 AND shard_count < $2",
            )
            .bind(&seed_key)
            .bind(width)
            .execute(pool)
            .await?;
            summary.gl_accounts += 1;
        }
    }

    // The accounts' shard rows. The insert trigger created `shard_count` rows when the account was
    // created; this also repairs an account that was widened after creation.
    let rows = sqlx::query(
        "SELECT id, account_type::text AS account_type FROM gl_accounts WHERE seed_key IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    let mut account_ids: Vec<Uuid> = Vec::new();
    let mut shard_ids: Vec<i16> = Vec::new();
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let account_type: String = row.try_get("account_type")?;
        let width = seeded_shard_width(&account_type);
        for shard in 0..width {
            account_ids.push(id);
            shard_ids.push(shard);
        }
    }
    if !account_ids.is_empty() {
        let inserted = sqlx::query(
            r#"INSERT INTO gl_account_shards (gl_account_id, shard_id)
               SELECT * FROM unnest($1::uuid[], $2::smallint[])
               ON CONFLICT (gl_account_id, shard_id) DO NOTHING"#,
        )
        .bind(&account_ids)
        .bind(&shard_ids)
        .execute(pool)
        .await?;
        summary.gl_account_shards_created += inserted.rows_affected();
    }
    Ok(())
}

async fn seed_admin_users(pool: &PgPool, summary: &mut SeedSummary) -> Result<(), SeedError> {
    for user in load_admin_users()? {
        let role = enums::UserRole::from_db_str(&user.role).ok_or_else(|| {
            SeedError::Data(format!("seed admin user has an unknown role {}", user.role))
        })?;
        let authorities = serde_json::to_string(&user.authorities)
            .map_err(|error| SeedError::Data(format!("admin authorities: {error}")))?;
        sqlx::query(
            r#"INSERT INTO users
                 (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                  mfa_required, status, password_hash, mfa_secret_ciphertext)
               VALUES ($1, now(), $2, $3::"UserRole", $4::jsonb, $5, $6, true,
                       'INVITED'::"UserStatus", NULL, NULL)
               ON CONFLICT (email) DO UPDATE SET
                 role = EXCLUDED.role,
                 authorities_map = EXCLUDED.authorities_map,
                 is_maker = EXCLUDED.is_maker,
                 is_checker = EXCLUDED.is_checker,
                 mfa_required = true,
                 password_hash = NULL,
                 mfa_secret_ciphertext = NULL,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(&user.email)
        .bind(role)
        .bind(authorities)
        .bind(user.is_maker)
        .bind(user.is_checker)
        .execute(pool)
        .await?;
        summary.admin_users += 1;
    }
    Ok(())
}

async fn seed_notification_templates(
    pool: &PgPool,
    summary: &mut SeedSummary,
) -> Result<(), SeedError> {
    for template in load_notification_templates()? {
        let confidentiality = enums::ConfidentialityClass::from_db_str(
            &template.confidentiality_class,
        )
        .ok_or_else(|| {
            SeedError::Data(format!(
                "template {} has an unknown confidentiality class {}",
                template.code, template.confidentiality_class
            ))
        })?;
        let channel = match template.channel.as_deref() {
            Some("SMS") => enums::NotificationChannel::Sms,
            Some("IN_APP") => enums::NotificationChannel::InApp,
            Some("EMAIL") | None => enums::NotificationChannel::Email,
            Some(other) => {
                return Err(SeedError::Data(format!(
                    "template {} has an unknown channel {other}",
                    template.code
                )))
            }
        };
        for (lang, text) in [
            (enums::NotificationLang::Ar, &template.ar),
            (enums::NotificationLang::En, &template.en),
        ] {
            sqlx::query(
                r#"INSERT INTO notification_templates
                     (id, updated_at, code, channel, lang, subject_template, body_template,
                      confidentiality_class, version, active)
                   VALUES ($1, now(), $2, $3::"NotificationChannel", $4::"NotificationLang", $5,
                           $6, $7::"ConfidentialityClass", 1, true)
                   ON CONFLICT (code, channel, lang, version) DO UPDATE SET
                     subject_template = EXCLUDED.subject_template,
                     body_template = EXCLUDED.body_template,
                     confidentiality_class = EXCLUDED.confidentiality_class,
                     active = true,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(&template.code)
            .bind(channel)
            .bind(lang)
            .bind(&text.subject)
            .bind(&text.body)
            .bind(confidentiality)
            .execute(pool)
            .await?;
            summary.notification_templates += 1;
        }
    }
    Ok(())
}

/// `ensureCommunicationTemplates`: the code-owned authentication rows, inserted with
/// `skipDuplicates` so an administrator's newer version is never overwritten.
async fn seed_communication_templates(
    pool: &PgPool,
    summary: &mut SeedSummary,
) -> Result<(), SeedError> {
    use pg_domain_comms::template::{
        NotificationChannel, NotificationLocale, NotificationTemplate,
    };

    let auth_codes: HashSet<&str> = [
        "LOGIN_MFA",
        "EMAIL_VERIFICATION",
        "PASSWORD_RESET",
        "PASSWORD_CHANGED",
    ]
    .into_iter()
    .collect();

    for template in NotificationTemplate::ALL {
        if !auth_codes.contains(template.code()) {
            continue;
        }
        let channel = match template.channel() {
            NotificationChannel::Email => enums::NotificationChannel::Email,
            NotificationChannel::Sms => enums::NotificationChannel::Sms,
            NotificationChannel::InApp => enums::NotificationChannel::InApp,
        };
        for locale in [NotificationLocale::Ar, NotificationLocale::En] {
            let lang = match locale {
                NotificationLocale::En => enums::NotificationLang::En,
                NotificationLocale::Ar => enums::NotificationLang::Ar,
            };
            let Some(body) = template.body_template(locale) else {
                continue;
            };
            let inserted = sqlx::query(
                r#"INSERT INTO notification_templates
                     (id, updated_at, code, channel, lang, subject_template, body_template,
                      confidentiality_class, version, active)
                   VALUES ($1, now(), $2, $3::"NotificationChannel", $4::"NotificationLang", $5,
                           $6, 'INTERNAL'::"ConfidentialityClass", 1, true)
                   ON CONFLICT (code, channel, lang, version) DO NOTHING"#,
            )
            .bind(Uuid::now_v7())
            .bind(template.code())
            .bind(channel)
            .bind(lang)
            .bind(template.subject_template(locale))
            .bind(body)
            .execute(pool)
            .await?;
            summary.communication_templates_created += inserted.rows_affected();
        }
    }
    Ok(())
}

async fn seed_commission_profile(
    pool: &PgPool,
    summary: &mut SeedSummary,
) -> Result<(), SeedError> {
    let effective = seeded_effective_from()?;
    sqlx::query(
        r#"INSERT INTO commission_profiles
             (id, updated_at, rail_code, calc_type, percentage_rate, flat_fee, min_fee,
              fee_bearer_default, rounding_mode, effective_from, version, seed_key)
           VALUES ($1, now(), 'default', 'PERCENTAGE'::"CommissionCalcType", $2, $3, $4,
                   'MERCHANT_ABSORBS'::"FeeBearer", 'HALF_UP', $5, 1, 'platform-default')
           ON CONFLICT (seed_key) DO NOTHING"#,
    )
    .bind(Uuid::now_v7())
    .bind(parse_decimal("0.030000")?)
    .bind(parse_decimal("0")?)
    .bind(parse_decimal("0")?)
    .bind(effective)
    .execute(pool)
    .await?;
    summary.commission_profiles += 1;
    Ok(())
}

async fn seed_reporting_rules(pool: &PgPool, summary: &mut SeedSummary) -> Result<(), SeedError> {
    let effective = seeded_effective_from()?;
    for rule in load_reporting_rules()? {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM reporting_rules WHERE source_reference = $1)",
        )
        .bind(&rule.source_reference)
        .fetch_one(pool)
        .await?;
        if exists {
            continue;
        }
        let report_type =
            enums::ReportingType::from_db_str(&rule.report_type).ok_or_else(|| {
                SeedError::Data(format!(
                    "reporting rule has an unknown report type {}",
                    rule.report_type
                ))
            })?;
        let status = enums::ReportingRuleStatus::from_db_str(&rule.status).ok_or_else(|| {
            SeedError::Data(format!(
                "reporting rule has an unknown status {}",
                rule.status
            ))
        })?;
        let mut formats: Vec<String> = Vec::with_capacity(rule.required_output_formats.len());
        for format in &rule.required_output_formats {
            // Validate each name against the generated enum, then bind text and cast the array;
            // sqlx does not implement `PgHasArrayType` for the generated enum types.
            enums::ReportOutputFormat::from_db_str(format).ok_or_else(|| {
                SeedError::Data(format!(
                    "reporting rule has an unknown output format {format}"
                ))
            })?;
            formats.push(format.clone());
        }
        let primary = enums::ReportOutputFormat::from_db_str(&rule.primary_output_format)
            .ok_or_else(|| {
                SeedError::Data(format!(
                    "reporting rule has an unknown primary output format {}",
                    rule.primary_output_format
                ))
            })?;
        sqlx::query(
            r#"INSERT INTO reporting_rules
                 (id, updated_at, authority, report_type, threshold_amount, window_seconds,
                  currency, conditions, source_reference, status, required_output_formats,
                  primary_output_format, effective_from)
               VALUES ($1, now(), 'CBL', $2::"ReportingType", $3, $4, 'LYD', '{}'::jsonb, $5,
                       $6::"ReportingRuleStatus", $7::text[]::"ReportOutputFormat"[], $8, $9)"#,
        )
        .bind(Uuid::now_v7())
        .bind(report_type)
        .bind(parse_decimal(&rule.threshold_amount)?)
        .bind(rule.window_seconds)
        .bind(&rule.source_reference)
        .bind(status)
        .bind(&formats)
        .bind(primary)
        .bind(effective)
        .execute(pool)
        .await?;
        summary.reporting_rules_created += 1;
    }
    Ok(())
}

async fn seed_guides(pool: &PgPool, summary: &mut SeedSummary) -> Result<(), SeedError> {
    let guides = load_guides()?;
    let effective = seeded_effective_from()?;
    let value = serde_json::to_string(&guides.support_config)
        .map_err(|error| SeedError::Data(format!("checkout support config: {error}")))?;
    sqlx::query(
        r#"INSERT INTO platform_settings
             (id, updated_at, key, scope, value_json, version, effective_from)
           VALUES ($1, now(), 'checkout.support_config', 'PLATFORM', $2::jsonb, 1, $3)
           ON CONFLICT (key, scope, version) DO UPDATE SET
             value_json = EXCLUDED.value_json,
             updated_at = now()"#,
    )
    .bind(Uuid::now_v7())
    .bind(value)
    .bind(effective)
    .execute(pool)
    .await?;
    summary.checkout_support_config = true;

    for (code, guide) in &guides.rail_help_guides {
        let value = serde_json::to_string(guide)
            .map_err(|error| SeedError::Data(format!("rail help guide {code}: {error}")))?;
        let updated = sqlx::query(
            "UPDATE rails SET help_guide_json = $2::jsonb, updated_at = now() WHERE code = $1",
        )
        .bind(code)
        .bind(value)
        .execute(pool)
        .await?;
        summary.rail_help_guides += updated.rows_affected();
    }
    Ok(())
}

async fn seed_chrome(pool: &PgPool, summary: &mut SeedSummary) -> Result<(), SeedError> {
    let user: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE email = 'security-admin@payment-gateway.internal'",
    )
    .fetch_optional(pool)
    .await?;
    // `prisma/seed.ts` skips chrome seeding when the security administrator is absent.
    if let Some(user) = user {
        summary.chrome_specs = chrome::seed_default_chrome_specs(pool, user).await?;
    }
    Ok(())
}

/// Runs the complete platform base seed.
///
/// # Errors
/// Returns [`SeedError`] when the schema version differs, a required row is missing or a
/// statement fails. A failure leaves earlier steps committed, exactly like the TypeScript seed;
/// every step is idempotent so a retry completes the run.
pub async fn seed_base(pool: &PgPool, options: &SeedOptions) -> Result<SeedSummary, SeedError> {
    if options.fake_rails.is_some() {
        return Err(SeedError::Config(
            "seed base no longer provisions Fake Rails blueprints; use `seed sandbox-providers`"
                .to_owned(),
        ));
    }
    ensure_schema_version(pool).await?;
    // The committed snapshots are verified before any write, so a hand-edited data file cannot
    // produce a half-seeded database.
    data::verify_snapshots()?;

    let mut summary = SeedSummary::default();
    seed_platform_settings(pool, &mut summary).await?;
    seed_gl_accounts(pool, &mut summary).await?;
    seed_admin_users(pool, &mut summary).await?;
    if options.chrome {
        seed_chrome(pool, &mut summary).await?;
    }
    seed_notification_templates(pool, &mut summary).await?;
    seed_commission_profile(pool, &mut summary).await?;
    seed_communication_templates(pool, &mut summary).await?;

    // `options.blueprints` is a deprecated no-op: the base seed never creates provider
    // integrations or credential sets. Emulated providers are provisioned explicitly by
    // `seed sandbox-providers`; official integrations use the admin integration flow.
    if options.blueprints {
        summary.blueprints = BlueprintCounts::default();
    }
    summary.credential_sets_created = 0;

    seed_reporting_rules(pool, &mut summary).await?;
    if options.guides {
        seed_guides(pool, &mut summary).await?;
    }

    if options.reconcile_chrome {
        summary.reconciled_chrome_defaults =
            chrome::reconcile_chrome_defaults(pool).await?.len() as u64;
    }

    Ok(summary)
}

/// Renders the summary as one redacted log line (no secret, no ciphertext).
#[must_use]
pub fn summary_line(summary: &SeedSummary) -> String {
    format!(
        "seed: {} platform settings, {} GL accounts ({} shards created), {} admin baselines, \
         {} chrome specs, {} notification templates ({} auth templates created), \
         {} commission profiles, {} gateways, {} rails, {} routes, \
         {} platform credential sets created, {} reporting rules created, {} rail help guides",
        summary.platform_settings,
        summary.gl_accounts,
        summary.gl_account_shards_created,
        summary.admin_users,
        summary.chrome_specs,
        summary.notification_templates,
        summary.communication_templates_created,
        summary.commission_profiles,
        summary.blueprints.gateways,
        summary.blueprints.rails,
        summary.blueprints.routes,
        summary.credential_sets_created,
        summary.reporting_rules_created,
        summary.rail_help_guides,
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::cli::admin;

    #[test]
    fn the_admin_baseline_matches_the_role_catalogue() {
        let users = load_admin_users().expect("admin users");
        assert_eq!(users.len(), 7);
        let mut emails = BTreeSet::new();
        for user in &users {
            assert!(emails.insert(user.email.clone()));
            assert_eq!(
                user.authorities,
                admin::role_authorities(&user.role)
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect::<Vec<_>>(),
                "authorities of {}",
                user.email
            );
            assert_eq!(
                (user.is_maker, user.is_checker),
                admin::role_flags(&user.role),
                "maker/checker of {}",
                user.email
            );
        }
        assert_eq!(
            emails.into_iter().collect::<Vec<_>>(),
            [
                "compliance@payment-gateway.internal",
                "finance@payment-gateway.internal",
                "gateway-admin@payment-gateway.internal",
                "mlro@payment-gateway.internal",
                "operator@payment-gateway.internal",
                "security-admin@payment-gateway.internal",
                "support@payment-gateway.internal",
            ]
        );
    }

    #[test]
    fn the_product_templates_are_the_nine_seeded_codes() {
        let templates = load_notification_templates().expect("templates");
        assert_eq!(templates.len(), 9);
        assert_eq!(
            templates
                .iter()
                .map(|template| template.code.as_str())
                .collect::<BTreeSet<_>>()
                .len(),
            9
        );
        let channel = |code: &str| {
            templates
                .iter()
                .find(|template| template.code == code)
                .and_then(|template| template.channel.clone())
                .unwrap_or_else(|| "EMAIL".to_owned())
        };
        assert_eq!(channel("LOGIN_MFA"), "SMS");
        assert_eq!(channel("IDENTITY_VERIFICATION"), "SMS");
        assert_eq!(channel("PAYMENT_SUCCEEDED"), "EMAIL");
        let login = templates
            .iter()
            .find(|template| template.code == "LOGIN_MFA")
            .expect("LOGIN_MFA");
        assert_eq!(login.confidentiality_class, "INTERNAL");
        assert!(login.en.body.contains("{{code}}"));
        assert!(login.ar.body.contains("{{code}}"));
    }

    #[test]
    fn the_system_account_seed_keys_are_the_typescript_ones() {
        assert_eq!(
            system_gl_account_seed_key("TREASURY", "LYD"),
            "system:TREASURY"
        );
        assert_eq!(
            system_gl_account_seed_key("TREASURY", "USD"),
            "system:TREASURY:USD"
        );
        assert_eq!(seeded_shard_width("TREASURY"), 128);
        assert_eq!(seeded_shard_width("GATEWAY_CLEARING"), 128);
        assert_eq!(seeded_shard_width("PLATFORM_INCOME"), 128);
        assert_eq!(seeded_shard_width("GATEWAY_FEE_EXPENSE"), 128);
        assert_eq!(seeded_shard_width("GATEWAY_FEE_ACCRUAL"), 128);
        assert_eq!(seeded_shard_width("PROVIDER_FEE_EXPENSE"), 128);
        assert_eq!(seeded_shard_width("MERCHANT_WALLET"), 64);
        assert_eq!(seeded_shard_width("SUSPENSE"), 16);
    }

    #[test]
    fn the_provisional_reporting_rule_is_the_seeded_one() {
        let rules = load_reporting_rules().expect("reporting rules");
        assert_eq!(rules.len(), 1);
        let rule = &rules[0];
        assert_eq!(rule.report_type, "SUSPICIOUS_ACTIVITY");
        assert_eq!(rule.threshold_amount, "50000.0000");
        assert_eq!(rule.window_seconds, 86_400);
        assert_eq!(
            rule.source_reference,
            "CBL-SUSPICIOUS-ACTIVITY-PROVISIONAL-001"
        );
        assert_eq!(rule.status, "PROVISIONAL");
        assert_eq!(rule.required_output_formats, ["XML"]);
        assert_eq!(rule.primary_output_format, "XML");
    }

    #[test]
    fn the_guides_snapshot_has_every_walkthrough() {
        let guides = load_guides().expect("guides");
        assert_eq!(guides.rail_help_guides.len(), 14);
        assert_eq!(
            guides
                .support_config
                .get("support_phone")
                .and_then(Value::as_str),
            Some("+218910000000")
        );
        assert!(guides.rail_help_guides.contains_key("edfali"));
    }

    #[test]
    fn summary_line_never_contains_a_secret_field() {
        let summary = SeedSummary::default();
        let line = summary_line(&summary);
        assert!(!line.contains("token"));
        assert!(!line.contains("ciphertext"));
    }
}
