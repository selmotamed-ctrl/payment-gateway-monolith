//! Reference loading, the run context and generator-to-generator facts.
//!
//! Port of `core-back/prisma/syntheticSeeder/context.ts`. The context owns the PRNG, the
//! timeline, the id factory, the in-memory dataset, the loaded baseline references and the facts
//! later generators continue (an AML hold that is released, a success that is later refunded, ...).
//!
//! References come from the baseline seed (`prisma/seed.ts`, `seedFakeRails.ts`) and are never
//! written by the synthetic seeder, except the defensive GL accounts of
//! [`crate::synthetic_seed::builders::ensure_system_accounts`].

use std::collections::{BTreeMap, BTreeSet};

use chrono::{NaiveDate, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::{PgPool, Row as SqlRow};

use crate::synthetic_seed::config::SyntheticSeedConfig;
use crate::synthetic_seed::dataset::Dataset;
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::ids::IdFactory;
use crate::synthetic_seed::prng::Prng;
use crate::synthetic_seed::timeline::{build_timeline, Timeline};

/// A baseline gateway.
#[derive(Debug, Clone, PartialEq)]
pub struct GatewayRef {
    pub id: String,
    pub code: String,
    pub kind: String,
    pub active_version_id: Option<String>,
}

/// A baseline gateway version with its environments.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionRef {
    pub id: String,
    pub gateway_id: String,
    pub gateway_code: String,
    pub version_number: i32,
    pub state: String,
    pub environments: Vec<(String, String)>, // (id, env)
}

/// A baseline rail.
#[derive(Debug, Clone, PartialEq)]
pub struct RailRef {
    pub id: String,
    pub code: String,
    pub collection_mode: String,
}

/// A baseline route with its pinned cost model.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteRef {
    pub id: String,
    pub rail_id: String,
    pub rail_code: String,
    pub gateway_id: String,
    pub gateway_code: String,
    pub credential_policy: String,
    pub cost_model: Option<Value>,
    pub status: String,
    pub health_state: String,
    pub min_amount: Option<Decimal>,
    pub max_amount: Option<Decimal>,
}

/// A baseline credential set.
#[derive(Debug, Clone, PartialEq)]
pub struct CredentialRef {
    pub id: String,
    pub gateway_id: String,
    pub gateway_code: String,
    pub env: String,
    pub owner_type: String,
    pub settlement_target: String,
    pub owner_merchant_id: Option<String>,
    pub status: String,
}

/// A baseline GL account (or one the seeder created defensively).
#[derive(Debug, Clone, PartialEq)]
pub struct GlRef {
    pub id: String,
    pub account_type: String,
    pub gateway_id: Option<String>,
    pub env: Option<String>,
    pub owner_id: Option<String>,
    pub credential_set_id: Option<String>,
    pub shard_count: u32,
    pub currency: Option<String>,
}

/// A baseline staff user.
#[derive(Debug, Clone, PartialEq)]
pub struct UserRef {
    pub id: String,
    pub email: String,
    pub role: String,
}

/// A baseline commission profile.
#[derive(Debug, Clone, PartialEq)]
pub struct CommissionProfileRef {
    pub id: String,
    pub merchant_id: Option<String>,
    pub application_id: Option<String>,
    pub rail_code: String,
    pub calc_type: String,
    pub flat_fee: Decimal,
    pub percentage_rate: Decimal,
    pub tiers_json: Option<Value>,
    pub min_fee: Decimal,
    pub max_fee: Option<Decimal>,
    pub effective_from: NaiveDateTime,
    pub effective_to: Option<NaiveDateTime>,
}

impl CommissionProfileRef {
    /// The pricing view of this profile.
    #[must_use]
    pub fn as_like(&self) -> crate::synthetic_seed::money::CommissionProfileLike {
        crate::synthetic_seed::money::CommissionProfileLike {
            calc_type: self.calc_type.clone(),
            flat_fee: self.flat_fee,
            percentage_rate: self.percentage_rate,
            min_fee: self.min_fee,
            max_fee: self.max_fee,
            tiers_json: self.tiers_json.clone(),
        }
    }
}

/// A baseline notification template.
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationTemplateRef {
    pub code: String,
    pub channel: String,
    pub lang: String,
}

/// A baseline statement source.
#[derive(Debug, Clone, PartialEq)]
pub struct StatementSourceRef {
    pub id: String,
    pub gateway_id: String,
    pub gateway_code: String,
    pub settlement_lag_days: i32,
    pub parser_config: Option<Value>,
}

/// A baseline confirmation channel.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfirmationChannelRef {
    pub id: String,
    pub gateway_version_id: String,
    pub channel_type: String,
}

/// Every baseline row the generators read (`SeedReferences`).
#[derive(Debug, Clone, Default)]
pub struct SeedReferences {
    pub gateways: Vec<GatewayRef>,
    pub versions: Vec<VersionRef>,
    pub rails: Vec<RailRef>,
    pub routes: Vec<RouteRef>,
    pub credentials: Vec<CredentialRef>,
    pub gl_accounts: Vec<GlRef>,
    pub admin_users: Vec<UserRef>,
    pub statement_sources: Vec<StatementSourceRef>,
    pub commission_profiles: Vec<CommissionProfileRef>,
    pub notification_templates: Vec<NotificationTemplateRef>,
    pub required_documents_setting: Option<Value>,
    pub confirmation_channels: Vec<ConfirmationChannelRef>,
    /// Per gateway code, the attempt-state variables its flows read (`STATE` parameters).
    pub gateway_state_keys: BTreeMap<String, Vec<String>>,
}

impl SeedReferences {
    /// Finds the LIVE/active version of a gateway.
    #[must_use]
    pub fn active_version_for(&self, gateway_id: &str) -> Option<&VersionRef> {
        self.versions
            .iter()
            .find(|version| version.gateway_id == gateway_id && version.state == "LIVE")
    }
}

/// The ownership mode of a settled attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipMode {
    Internal,
    PlatformClearing,
    MerchantDirect,
}

impl OwnershipMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Internal => "INTERNAL",
            Self::PlatformClearing => "PLATFORM_CLEARING",
            Self::MerchantDirect => "MERCHANT_DIRECT",
        }
    }
}

/// The authoritative status the Fake Rails emulator holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayTruth {
    Paid,
    Failed,
    Pending,
}

impl GatewayTruth {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paid => "PAID",
            Self::Failed => "FAILED",
            Self::Pending => "PENDING",
        }
    }
}

/// The intent kind of an attempt row (`AttemptMeta.kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptKind {
    Normal,
    LateSuccess,
    Suspense,
    Conflict,
    StuckUnknown,
    ManualReview,
    AmlHeld,
    AmlReleased,
    AmlVoided,
    Live,
}

impl AttemptKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::LateSuccess => "LATE_SUCCESS",
            Self::Suspense => "SUSPENSE",
            Self::Conflict => "CONFLICT",
            Self::StuckUnknown => "STUCK_UNKNOWN",
            Self::ManualReview => "MANUAL_REVIEW",
            Self::AmlHeld => "AML_HELD",
            Self::AmlReleased => "AML_RELEASED",
            Self::AmlVoided => "AML_VOIDED",
            Self::Live => "LIVE",
        }
    }
}

/// A refund generator 07 appends after settlement.
#[derive(Debug, Clone, PartialEq)]
pub struct RefundMeta {
    pub at: NaiveDateTime,
    pub amount: Decimal,
    pub full: bool,
}

/// Generator-to-generator attempt facts (`AttemptMeta`).
#[derive(Debug, Clone)]
pub struct AttemptMeta {
    pub path: Vec<String>,
    pub times: Vec<NaiveDateTime>,
    pub kind: AttemptKind,
    pub ownership_mode: OwnershipMode,
    pub fee_accrual: bool,
    pub gateway_id: String,
    pub gateway_code: String,
    pub wallet_gl_account_id: String,
    pub wallet_id: String,
    pub rail_mode: String,
    pub reached_gateway: bool,
    pub gateway_truth: Option<GatewayTruth>,
    pub aml_case_status: Option<String>,
    pub aml_severity: Option<String>,
    pub hold_entry_id: Option<String>,
    pub refund: Option<RefundMeta>,
    pub dispute_at: Option<NaiveDateTime>,
    pub failure_code: Option<String>,
    pub post_settlement: Option<String>,
}

impl AttemptMeta {
    /// The current status is always the last path entry.
    #[must_use]
    pub fn status(&self) -> Option<&str> {
        self.path.last().map(String::as_str)
    }
}

/// A merchant's final onboarding facts (`MerchantInfo`).
#[derive(Debug, Clone, Default)]
pub struct MerchantJoinInfo {
    pub request_id: String,
    pub status: String,
    pub reviewer_id: Option<String>,
    pub proposed_at: Option<NaiveDateTime>,
    pub decided_at: Option<NaiveDateTime>,
    pub four_eyes: bool,
}

/// A merchant wallet fact.
#[derive(Debug, Clone, PartialEq)]
pub struct MerchantWallet {
    pub id: String,
    pub gl_account_id: String,
    pub created_at: NaiveDateTime,
    pub status: String,
}

/// A merchant's lifecycle facts (`MerchantInfo`).
#[derive(Debug, Clone)]
pub struct MerchantInfo {
    pub id: String,
    pub status: String,
    pub category_code: String,
    pub ticket_min: f64,
    pub ticket_max: f64,
    pub pos: bool,
    pub created_at: NaiveDateTime,
    pub activated_at: Option<NaiveDateTime>,
    pub stopped_at: Option<NaiveDateTime>,
    pub suspension_reason: Option<String>,
    pub admin_user_id: Option<String>,
    pub wallets: Vec<MerchantWallet>,
    pub application_ids: Vec<String>,
    pub negative_balance_ceiling: Decimal,
    pub join: Option<MerchantJoinInfo>,
}

/// How a pending secret is encrypted. Both modes use `Vault::encryptSecret` in TypeScript
/// (`VaultContextCipher` delegates to it); the flag is kept for parity and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingSecretMode {
    Secret,
    Context,
}

/// A sensitive column filled by the async Vault pass before the bulk write.
#[derive(Debug, Clone)]
pub struct PendingSecret {
    pub collection: &'static str,
    pub row_id: String,
    pub field: &'static str,
    pub plaintext: String,
    pub key_id: String,
    pub mode: PendingSecretMode,
}

/// The mutable facts generators share (`SeederMeta`).
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub attempts: BTreeMap<String, AttemptMeta>,
    pub merchants: BTreeMap<String, MerchantInfo>,
    pub pending_secrets: Vec<PendingSecret>,
    /// `${refType}:${refId}` of every posted journal entry.
    pub journal_keys: BTreeSet<String>,
    pub system_user_id: Option<String>,
    pub account_cache: BTreeMap<String, String>,
    pub pending_version_ids: Vec<String>,
    pub rolled_back_version_ids: Vec<String>,
}

/// A per-shard month-end checkpoint (`ShardCheckpointSnapshot`).
#[derive(Debug, Clone, PartialEq)]
pub struct ShardCheckpoint {
    pub gl_account_id: String,
    pub shard_id: i16,
    pub balance: Decimal,
    pub seq: i64,
    pub at: NaiveDateTime,
}

/// The run context handed to every generator.
#[derive(Debug)]
pub struct SeederContext {
    pub config: SyntheticSeedConfig,
    /// Target execution-plane name (`LIVE` or `SANDBOX`); every plane-fenced child row must
    /// carry this value (`gateway_environments`, `gateway_auth`, `credential_sets`,
    /// `confirmation_channels`, `payment_links`, `payment_attempts`, `access_tokens`).
    pub execution_plane: String,
    pub rng: Prng,
    pub timeline: Timeline,
    pub dataset: Dataset,
    pub refs: SeedReferences,
    pub checkpoints: BTreeMap<String, ShardCheckpoint>,
    pub meta: Meta,
    id_factory: IdFactory,
}

impl SeederContext {
    /// Builds a context from already-loaded references (DB-free tests use this).
    #[must_use]
    pub fn build(config: SyntheticSeedConfig, refs: SeedReferences) -> Self {
        let rng = Prng::new(&config.seed_key);
        let timeline = build_timeline(config.now, config.volumes.years_span);
        let id_factory = IdFactory::new(&config.namespace, &config.seed_key);
        Self {
            config,
            execution_plane: "LIVE".to_string(),
            rng,
            timeline,
            dataset: Dataset::new(),
            refs,
            checkpoints: BTreeMap::new(),
            meta: Meta::default(),
            id_factory,
        }
    }

    /// The next namespaced id.
    pub fn next_id(&mut self, entity: &str) -> Result<String, SyntheticSeedError> {
        self.id_factory.next_id(entity)
    }

    /// The id prefix (diagnostics/tests).
    #[must_use]
    pub fn id_prefix(&self) -> &str {
        self.id_factory.prefix()
    }

    /// The active LIVE version of a gateway.
    #[must_use]
    pub fn live_version_of(&self, gateway_id: &str) -> Option<String> {
        let gateway = self
            .refs
            .gateways
            .iter()
            .find(|candidate| candidate.id == gateway_id)?;
        if let Some(active) = &gateway.active_version_id {
            if let Some(version) = self.refs.versions.iter().find(|v| v.id == *active) {
                return Some(version.id.clone());
            }
        }
        self.refs
            .versions
            .iter()
            .find(|version| version.gateway_id == gateway_id && version.state == "LIVE")
            .map(|version| version.id.clone())
    }

    /// The current UTC instant truncated to milliseconds (`timestamp(3)` columns).
    #[must_use]
    pub fn now_ms(&self) -> NaiveDateTime {
        truncate_millis(Utc::now().naive_utc())
    }
}

/// Truncates to whole milliseconds, matching `timestamp(3)` storage.
#[must_use]
pub fn truncate_millis(value: NaiveDateTime) -> NaiveDateTime {
    let millis = value.and_utc().timestamp_millis();
    chrono::DateTime::from_timestamp_millis(millis)
        .map(|utc| utc.naive_utc())
        .unwrap_or(value)
}

fn optional_decimal(row: &sqlx::postgres::PgRow, column: &str) -> Option<Decimal> {
    row.try_get::<Option<Decimal>, _>(column).ok().flatten()
}

/// Loads every baseline reference (`loadReferences`).
pub async fn load_references(pool: &PgPool) -> Result<SeedReferences, SyntheticSeedError> {
    let mut refs = SeedReferences::default();

    let gateway_rows = sqlx::query(
        r#"SELECT id::text AS id, code, kind::text AS kind, active_version_id::text AS active_version_id
           FROM gateways
          WHERE provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .fetch_all(pool)
    .await?;
    for row in &gateway_rows {
        refs.gateways.push(GatewayRef {
            id: row.try_get("id")?,
            code: row.try_get("code")?,
            kind: row.try_get("kind")?,
            active_version_id: row.try_get("active_version_id")?,
        });
    }

    let version_rows = sqlx::query(
        r#"SELECT gv.id::text AS id, gv.gateway_id::text AS gateway_id, g.code AS gateway_code,
                  gv.version_number, gv.state::text AS state
           FROM gateway_versions gv JOIN gateways g ON g.id = gv.gateway_id
          WHERE g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .fetch_all(pool)
    .await?;
    let environment_rows = sqlx::query(
        r#"SELECT e.id::text AS id, e.gateway_version_id::text AS gateway_version_id, e.env::text AS env
           FROM gateway_environments e
           JOIN gateway_versions gv ON gv.id = e.gateway_version_id
           JOIN gateways g ON g.id = gv.gateway_id
          WHERE g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment"
            AND e.env::text = (SELECT plane::text FROM system_execution_plane WHERE id = 1)"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &version_rows {
        let id: String = row.try_get("id")?;
        let environments = environment_rows
            .iter()
            .filter(|environment| {
                environment
                    .try_get::<String, _>("gateway_version_id")
                    .map(|value| value == id)
                    .unwrap_or(false)
            })
            .filter_map(|environment| {
                Some((
                    environment.try_get::<String, _>("id").ok()?,
                    environment.try_get::<String, _>("env").ok()?,
                ))
            })
            .collect();
        refs.versions.push(VersionRef {
            id,
            gateway_id: row.try_get("gateway_id")?,
            gateway_code: row.try_get("gateway_code")?,
            version_number: row.try_get("version_number")?,
            state: row.try_get("state")?,
            environments,
        });
    }

    let rail_rows = sqlx::query(
        r#"SELECT rl.id::text AS id, rl.code, rl.collection_mode::text AS collection_mode
           FROM rails rl
          WHERE EXISTS (
                SELECT 1 FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id
                 WHERE r.rail_id = rl.id
                   AND g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
                   AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment"
          )"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &rail_rows {
        refs.rails.push(RailRef {
            id: row.try_get("id")?,
            code: row.try_get("code")?,
            collection_mode: row.try_get("collection_mode")?,
        });
    }

    let route_rows = sqlx::query(
        r#"SELECT r.id::text AS id, r.rail_id::text AS rail_id, rl.code AS rail_code,
                  r.gateway_id::text AS gateway_id, g.code AS gateway_code,
                  r.credential_policy::text AS credential_policy, r.cost_model,
                  r.status::text AS status, r.health_state::text AS health_state,
                  r.min_amount, r.max_amount
           FROM rail_routes r
           JOIN rails rl ON rl.id = r.rail_id
           JOIN gateways g ON g.id = r.gateway_id
          WHERE g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .fetch_all(pool)
    .await?;
    for row in &route_rows {
        refs.routes.push(RouteRef {
            id: row.try_get("id")?,
            rail_id: row.try_get("rail_id")?,
            rail_code: row.try_get("rail_code")?,
            gateway_id: row.try_get("gateway_id")?,
            gateway_code: row.try_get("gateway_code")?,
            credential_policy: row.try_get("credential_policy")?,
            cost_model: row.try_get::<Option<Value>, _>("cost_model")?,
            status: row.try_get("status")?,
            health_state: row.try_get("health_state")?,
            min_amount: optional_decimal(row, "min_amount"),
            max_amount: optional_decimal(row, "max_amount"),
        });
    }

    // The seeder writes into one physical plane. Since v38 the LIVE database rejects SANDBOX
    // rows (and the sandbox database rejects LIVE rows), so only load the credential sets that
    // belong to this database's plane. Otherwise `pick_route` can select an 8% SANDBOX credential
    // while seeding the LIVE database and the attempt insert trips the plane fence.
    let plane: String =
        sqlx::query_scalar("SELECT plane::text FROM system_execution_plane WHERE id = 1")
            .fetch_optional(pool)
            .await?
            .unwrap_or_else(|| "LIVE".to_owned());
    let credential_rows = sqlx::query(
        r#"SELECT c.id::text AS id, c.gateway_id::text AS gateway_id, g.code AS gateway_code,
                  c.env::text AS env, c.owner_type::text AS owner_type,
                  c.settlement_target::text AS settlement_target,
                  c.owner_merchant_id::text AS owner_merchant_id, c.status::text AS status
           FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id
          WHERE c.env::text = $1
            AND g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .bind(&plane)
    .fetch_all(pool)
    .await?;
    for row in &credential_rows {
        refs.credentials.push(CredentialRef {
            id: row.try_get("id")?,
            gateway_id: row.try_get("gateway_id")?,
            gateway_code: row.try_get("gateway_code")?,
            env: row.try_get("env")?,
            owner_type: row.try_get("owner_type")?,
            settlement_target: row.try_get("settlement_target")?,
            owner_merchant_id: row.try_get("owner_merchant_id")?,
            status: row.try_get("status")?,
        });
    }

    let gl_rows = sqlx::query(
        r#"SELECT id::text AS id, account_type::text AS account_type, gateway_id::text AS gateway_id,
                  env, owner_id, credential_set_id::text AS credential_set_id,
                  shard_count, currency
           FROM gl_accounts
          WHERE gateway_id IS NULL OR gateway_id IN (
                SELECT id FROM gateways
                 WHERE provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
                   AND provider_environment = 'EMULATOR'::"ProviderEnvironment"
          )"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &gl_rows {
        let shard_count: i16 = row.try_get("shard_count").unwrap_or(1);
        refs.gl_accounts.push(GlRef {
            id: row.try_get("id")?,
            account_type: row.try_get("account_type")?,
            gateway_id: row.try_get("gateway_id")?,
            env: row.try_get("env")?,
            owner_id: row.try_get("owner_id")?,
            credential_set_id: row.try_get("credential_set_id")?,
            shard_count: u32::try_from(shard_count).unwrap_or(1),
            currency: row.try_get("currency")?,
        });
    }

    let user_rows = sqlx::query(
        r#"SELECT id::text AS id, email, role::text AS role
           FROM users
           WHERE merchant_id IS NULL
             AND role IN ('GATEWAY_ADMIN','SECURITY_ADMIN','FINANCE','OPERATOR','COMPLIANCE','MLRO','SUPPORT')"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &user_rows {
        refs.admin_users.push(UserRef {
            id: row.try_get("id")?,
            email: row.try_get("email")?,
            role: row.try_get("role")?,
        });
    }

    let statement_rows = sqlx::query(
        r#"SELECT s.id::text AS id, s.gateway_id::text AS gateway_id, g.code AS gateway_code,
                  s.settlement_lag_days, s.parser_config
           FROM statement_sources s JOIN gateways g ON g.id = s.gateway_id
          WHERE g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .fetch_all(pool)
    .await?;
    for row in &statement_rows {
        refs.statement_sources.push(StatementSourceRef {
            id: row.try_get("id")?,
            gateway_id: row.try_get("gateway_id")?,
            gateway_code: row.try_get("gateway_code")?,
            settlement_lag_days: row.try_get("settlement_lag_days")?,
            parser_config: row.try_get::<Option<Value>, _>("parser_config")?,
        });
    }

    let profile_rows = sqlx::query(
        r#"SELECT id::text AS id, merchant_id::text AS merchant_id,
                  application_id::text AS application_id, rail_code,
                  calc_type::text AS calc_type, flat_fee, percentage_rate, tiers_json,
                  min_fee, max_fee, effective_from, effective_to
           FROM commission_profiles
           WHERE merchant_id IS NULL AND application_id IS NULL"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &profile_rows {
        refs.commission_profiles.push(CommissionProfileRef {
            id: row.try_get("id")?,
            merchant_id: row.try_get("merchant_id")?,
            application_id: row.try_get("application_id")?,
            rail_code: row.try_get("rail_code")?,
            calc_type: row.try_get("calc_type")?,
            flat_fee: row.try_get("flat_fee")?,
            percentage_rate: row.try_get("percentage_rate")?,
            tiers_json: row.try_get::<Option<Value>, _>("tiers_json")?,
            min_fee: row.try_get("min_fee")?,
            max_fee: optional_decimal(row, "max_fee"),
            effective_from: row.try_get("effective_from")?,
            effective_to: row.try_get("effective_to")?,
        });
    }

    let template_rows = sqlx::query(
        r#"SELECT code, channel::text AS channel, lang::text AS lang
           FROM notification_templates WHERE active = true"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &template_rows {
        refs.notification_templates.push(NotificationTemplateRef {
            code: row.try_get("code")?,
            channel: row.try_get("channel")?,
            lang: row.try_get("lang")?,
        });
    }

    let channel_rows = sqlx::query(
        r#"SELECT cc.id::text AS id, cc.gateway_version_id::text AS gateway_version_id,
                  cc.type::text AS channel_type
           FROM confirmation_channels cc
           JOIN gateway_versions gv ON gv.id = cc.gateway_version_id
           JOIN gateways g ON g.id = gv.gateway_id
          WHERE g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment"
            AND cc.execution_plane::text = (SELECT plane::text FROM system_execution_plane WHERE id = 1)"#,
    )
    .fetch_all(pool)
    .await?;
    for row in &channel_rows {
        refs.confirmation_channels.push(ConfirmationChannelRef {
            id: row.try_get("id")?,
            gateway_version_id: row.try_get("gateway_version_id")?,
            channel_type: row.try_get("channel_type")?,
        });
    }

    let state_rows = sqlx::query(
        r#"SELECT sp.key, sp.selector, g.code AS gateway_code
           FROM step_parameters sp
           JOIN flow_steps fs ON fs.id = sp.step_id
           JOIN flows f ON f.id = fs.flow_id
           JOIN gateway_versions gv ON gv.id = f.gateway_version_id
           JOIN gateways g ON g.id = gv.gateway_id
           WHERE sp.source = 'STATE' AND f.phase NOT IN ('REFUND','VOID')
             AND g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
             AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .fetch_all(pool)
    .await?;
    let mut state_keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in &state_rows {
        let code: String = row.try_get("gateway_code")?;
        let selector: Option<String> = row.try_get("selector")?;
        let key: String = row.try_get("key")?;
        state_keys
            .entry(code)
            .or_default()
            .insert(selector.unwrap_or(key));
    }
    refs.gateway_state_keys = state_keys
        .into_iter()
        .map(|(code, keys)| (code, keys.into_iter().collect()))
        .collect();

    let setting = sqlx::query(
        r#"SELECT value_json FROM platform_settings
           WHERE key = 'onboarding.required_documents'
           ORDER BY version DESC LIMIT 1"#,
    )
    .fetch_optional(pool)
    .await?;
    refs.required_documents_setting =
        setting.and_then(|row| row.try_get::<Value, _>("value_json").ok());

    Ok(refs)
}

/// Ensures the canonical disabled system-drafter principal exists, returning its id.
///
/// Port of `ensureSystemAutomationUser` (`engine/governance/GovernanceExecution.ts`) as used by
/// the seeder: the running core may already have created the row with a database-assigned UUID, so
/// the seeder must reuse that id instead of generating a second one for the same unique e-mail.
pub async fn ensure_system_automation_user(pool: &PgPool) -> Result<String, SyntheticSeedError> {
    use pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL;

    if let Some(id) = sqlx::query_scalar::<_, String>("SELECT id::text FROM users WHERE email = $1")
        .bind(SYSTEM_AUTOMATION_EMAIL)
        .fetch_optional(pool)
        .await?
    {
        return Ok(id);
    }
    let id = uuid::Uuid::now_v7();
    sqlx::query(
        r#"INSERT INTO users
             (id, created_at, updated_at, merchant_id, email, phone, password_hash, role,
              authorities_map, app_scope_ids, is_maker, is_checker, mfa_required,
              mfa_secret_ciphertext, invitation_token_hash, invitation_expires_at, invited_by,
              status, academy_progress_json)
           VALUES ($1, now(), now(), NULL, $2, NULL, NULL, 'OPERATOR',
                   '{}'::jsonb, '[]'::jsonb, false, false, false, NULL, NULL, NULL, NULL,
                   'DISABLED', NULL)
           ON CONFLICT (email) DO NOTHING"#,
    )
    .bind(id)
    .bind(SYSTEM_AUTOMATION_EMAIL)
    .execute(pool)
    .await?;
    let stored = sqlx::query_scalar::<_, String>("SELECT id::text FROM users WHERE email = $1")
        .bind(SYSTEM_AUTOMATION_EMAIL)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| {
            SyntheticSeedError::generation(
                "the system automation principal could not be created or found",
            )
        })?;
    Ok(stored)
}

/// The SQL guard used by the writer to reject an impossible reference set early.
pub fn require_baseline(refs: &SeedReferences) -> Result<(), SyntheticSeedError> {
    if refs.gateways.is_empty() || refs.rails.is_empty() {
        return Err(SyntheticSeedError::Blocked(
            "No emulated Fake Rails gateways/rails found. Run `core-rs seed testing-live-providers` (attested testing-server Live) or `core-rs seed sandbox-providers` (Sandbox) first."
                .to_string(),
        ));
    }
    Ok(())
}

/// Pre-flight guard for a real synthetic run: the filtered reference set must include emulated
/// gateways with versions, active routes and a usable platform credential set for the plane.
pub fn require_synthetic_baseline(
    refs: &SeedReferences,
    plane: &str,
) -> Result<(), SyntheticSeedError> {
    require_baseline(refs)?;
    let active_route = refs.routes.iter().any(|route| route.status == "ACTIVE");
    let platform_credential = refs
        .credentials
        .iter()
        .any(|credential| credential.owner_type == "PLATFORM" && credential.status != "REVOKED");
    if refs.versions.is_empty() || !active_route || !platform_credential {
        return Err(SyntheticSeedError::Blocked(format!(
            "SEEDER_BLOCKED_NO_EMULATED_PROVIDER_BASELINE: no usable emulated Fake Rails provider baseline for the {plane} plane (need a gateway version, an ACTIVE route and a PLATFORM credential set); run `core-rs seed testing-live-providers` on an attested non-production testing server Live database or `core-rs seed sandbox-providers` on the Sandbox database, or configure emulated providers through the admin integration flow"
        )));
    }
    Ok(())
}

/// Converts a date to the audit's naive midnight UTC.
#[must_use]
pub fn date_at_midnight(date: NaiveDate) -> NaiveDateTime {
    date.and_hms_opt(0, 0, 0).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use chrono::Timelike;

    fn config() -> SyntheticSeedConfig {
        SyntheticSeedConfig {
            profile: SyntheticProfile::Compact,
            seed_key: "unit".to_string(),
            namespace: "synthv1".to_string(),
            volumes: PROFILES.compact,
            now: NaiveDate::from_ymd_opt(2026, 11, 28)
                .and_then(|date| date.and_hms_opt(12, 0, 0))
                .expect("valid date"),
        }
    }

    fn references() -> SeedReferences {
        SeedReferences {
            gateways: vec![GatewayRef {
                id: "00000000-0000-7000-8000-000000000001".to_string(),
                code: "testgw".to_string(),
                kind: "EXTERNAL".to_string(),
                active_version_id: Some("00000000-0000-7000-8000-000000000002".to_string()),
            }],
            versions: vec![VersionRef {
                id: "00000000-0000-7000-8000-000000000002".to_string(),
                gateway_id: "00000000-0000-7000-8000-000000000001".to_string(),
                gateway_code: "testgw".to_string(),
                version_number: 1,
                state: "LIVE".to_string(),
                environments: vec![],
            }],
            rails: vec![RailRef {
                id: "00000000-0000-7000-8000-000000000003".to_string(),
                code: "testrail".to_string(),
                collection_mode: "OTP_PULL".to_string(),
            }],
            ..SeedReferences::default()
        }
    }

    #[test]
    fn build_context_is_deterministic() {
        let first = SeederContext::build(config(), references());
        let second = SeederContext::build(config(), references());
        assert_eq!(first.id_prefix(), second.id_prefix());
        assert_eq!(
            first.live_version_of(&references().gateways[0].id),
            Some("00000000-0000-7000-8000-000000000002".to_string())
        );
    }

    #[test]
    fn missing_baseline_is_refused() {
        assert!(require_baseline(&SeedReferences::default()).is_err());
        assert!(require_baseline(&references()).is_ok());
    }

    #[test]
    fn unusable_emulated_baseline_names_the_recovery_commands() {
        let mut refs = references();
        refs.versions.clear();
        let error = require_synthetic_baseline(&refs, "LIVE")
            .expect_err("missing emulated version must be refused");
        let text = error.to_string();
        assert!(text.contains("seed testing-live-providers"), "{text}");
        assert!(text.contains("seed sandbox-providers"), "{text}");

        let mut refs = references();
        refs.credentials.clear();
        let error = require_synthetic_baseline(&refs, "LIVE")
            .expect_err("missing platform credential must be refused");
        assert!(error
            .to_string()
            .contains("SEEDER_BLOCKED_NO_EMULATED_PROVIDER_BASELINE"));
    }

    #[test]
    fn millis_are_truncated() {
        let value = NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_micro_opt(12, 0, 0, 123_456))
            .expect("date");
        let truncated = truncate_millis(value);
        assert_eq!(truncated.nanosecond(), 123_000_000);
    }
}
