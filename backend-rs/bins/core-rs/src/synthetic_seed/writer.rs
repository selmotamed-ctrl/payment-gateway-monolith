//! The topological, chunked bulk writer.
//!
//! Port of `core-back/prisma/syntheticSeeder/sync/bulkDataWriter.ts`.
//!
//! * rows are inserted in foreign-key order ([`WRITE_ORDER`]); parents before children,
//!   `gl_account_shards` **after** the journal lines they count and the checkpoints after the
//!   shards;
//! * every table is written in 250-row `INSERT … VALUES` chunks with `ON CONFLICT DO NOTHING`
//!   (Prisma's `createMany({ skipDuplicates: true })`); the chunk is smaller than TypeScript's
//!   2 500 because PostgreSQL's parameter limit (65 535) is reached earlier by a 46-column table;
//! * shard rows and per-shard checkpoints are `INSERT … SELECT FROM unnest(...) ON CONFLICT DO
//!   UPDATE`, exactly like the TypeScript writer (the DB trigger already created the shard rows);
//! * a row missing a field the spec expects is a typed error, never a silently short insert.
//!
//! The writer is deliberately not one big transaction (TypeScript is not either); an interrupted
//! run leaves the previous chunks committed and the post-seed audit fails instead of passing
//! silently. Each statement is atomic.
//!
//! # Enum columns
//!
//! `sqlx` binds a `String` parameter with the `text` OID. PostgreSQL does not implicitly cast
//! `text` to an enum in an INSERT target, so every enum column appends an explicit
//! `::"EnumName"` cast after its placeholder. That keeps the spec a flat table of names and keeps
//! the generated schema the source of truth for the type names.

use std::collections::BTreeSet;

use chrono::{NaiveDate, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, PgPool, Postgres};
use uuid::Uuid;

use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;

/// One column of a table spec.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    /// The dataset key (camelCase).
    pub field: &'static str,
    /// The physical column (snake_case).
    pub column: &'static str,
    pub kind: SqlKind,
}

/// The physical SQL type of a column.
#[derive(Debug, Clone, Copy)]
pub enum SqlKind {
    Uuid,
    Text,
    /// Text bound with an explicit `::"Type"` enum cast.
    Enum(&'static str),
    Json,
    Decimal,
    Bool,
    Int,
    SmallInt,
    BigInt,
    Timestamp,
    Date,
    TextArray,
    Bytes,
}

/// A table spec.
#[derive(Debug, Clone, Copy)]
pub struct TableSpec {
    pub table: &'static str,
    pub columns: &'static [Column],
}

macro_rules! col {
    ($field:literal, $column:literal, $kind:expr) => {
        Column {
            field: $field,
            column: $column,
            kind: $kind,
        }
    };
}

const USERS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("email", "email", SqlKind::Text),
    col!("phone", "phone", SqlKind::Text),
    col!("passwordHash", "password_hash", SqlKind::Text),
    col!("role", "role", SqlKind::Enum("UserRole")),
    col!("authoritiesMap", "authorities_map", SqlKind::Json),
    col!("appScopeIds", "app_scope_ids", SqlKind::Json),
    col!("isMaker", "is_maker", SqlKind::Bool),
    col!("isChecker", "is_checker", SqlKind::Bool),
    col!("mfaRequired", "mfa_required", SqlKind::Bool),
    col!(
        "mfaSecretCiphertext",
        "mfa_secret_ciphertext",
        SqlKind::Text
    ),
    col!(
        "invitationTokenHash",
        "invitation_token_hash",
        SqlKind::Text
    ),
    col!(
        "invitationExpiresAt",
        "invitation_expires_at",
        SqlKind::Timestamp
    ),
    col!("invitedById", "invited_by", SqlKind::Uuid),
    col!("status", "status", SqlKind::Enum("UserStatus")),
    col!(
        "academyProgressJson",
        "academy_progress_json",
        SqlKind::Json
    ),
];

const USER_IDENTITIES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("userId", "user_id", SqlKind::Uuid),
    col!("kind", "kind", SqlKind::Enum("IdentityKind")),
    col!(
        "identifierNormalized",
        "identifier_normalized",
        SqlKind::Text
    ),
    col!("providerSubject", "provider_subject", SqlKind::Text),
    col!("verifiedAt", "verified_at", SqlKind::Timestamp),
    col!("isPrimary", "is_primary", SqlKind::Bool),
    col!("lastUsedAt", "last_used_at", SqlKind::Timestamp),
];

const MERCHANTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("version", "version", SqlKind::Int),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("legalName", "legal_name", SqlKind::Text),
    col!("tradeName", "trade_name", SqlKind::Text),
    col!("displayName", "display_name", SqlKind::Text),
    col!("logoUrl", "logo_url", SqlKind::Text),
    col!("supportEmail", "support_email", SqlKind::Text),
    col!("supportPhone", "support_phone", SqlKind::Text),
    col!("taxId", "tax_id", SqlKind::Text),
    col!("registrationNo", "registration_no", SqlKind::Text),
    col!("businessCategory", "business_category", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("MerchantStatus")),
    col!("kybStatus", "kyb_status", SqlKind::Enum("KybStatus")),
    col!("riskTier", "risk_tier", SqlKind::Enum("RiskTier")),
    col!("onboardingChannel", "onboarding_channel", SqlKind::Text),
    col!("country", "country", SqlKind::Text),
    col!("contactPhone", "contact_phone", SqlKind::Text),
    col!("contactEmail", "contact_email", SqlKind::Text),
    col!("activatedAt", "activated_at", SqlKind::Timestamp),
    col!("suspendedAt", "suspended_at", SqlKind::Timestamp),
    col!(
        "suspensionReasonCode",
        "suspension_reason_code",
        SqlKind::Text
    ),
    col!("suspensionNotes", "suspension_notes", SqlKind::Text),
    col!("closedAt", "closed_at", SqlKind::Timestamp),
    col!("closedReasonCode", "closed_reason_code", SqlKind::Text),
    col!("closedNotes", "closed_notes", SqlKind::Text),
    col!(
        "commissionReceivableCeiling",
        "commission_receivable_ceiling",
        SqlKind::Decimal
    ),
    col!(
        "negativeBalanceCeiling",
        "negative_balance_ceiling",
        SqlKind::Decimal
    ),
    col!(
        "payoutBankDetailsJson",
        "payout_bank_details_json",
        SqlKind::Json
    ),
    col!("payoutAccountHash", "payout_account_hash", SqlKind::Text),
    col!("nextKybReviewAt", "next_kyb_review_at", SqlKind::Timestamp),
];

const JOIN_REQUESTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("submittedByUserId", "submitted_by_user_id", SqlKind::Uuid),
    col!("status", "status", SqlKind::Enum("JoinRequestStatus")),
    col!(
        "onboardingChannel",
        "onboarding_channel",
        SqlKind::Enum("OnboardingChannel")
    ),
    col!("submittedAt", "submitted_at", SqlKind::Timestamp),
    col!("assignedReviewerId", "assigned_reviewer_id", SqlKind::Uuid),
    col!("slaDueAt", "sla_due_at", SqlKind::Timestamp),
    col!("screeningId", "screening_id", SqlKind::Uuid),
    col!(
        "proposedRiskTier",
        "proposed_risk_tier",
        SqlKind::Enum("RiskTier")
    ),
    col!("fourEyesRequired", "four_eyes_required", SqlKind::Bool),
    col!("fourEyesReasons", "four_eyes_reasons", SqlKind::Json),
    col!("decision", "decision", SqlKind::Text),
    col!("decisionReasonCode", "decision_reason_code", SqlKind::Text),
    col!("decisionNotes", "decision_notes", SqlKind::Text),
    col!("infoRequestJson", "info_request_json", SqlKind::Json),
    col!("profileJson", "profile_json", SqlKind::Json),
    col!(
        "reviewChecklistJson",
        "review_checklist_json",
        SqlKind::Json
    ),
    col!("duplicateFlagsJson", "duplicate_flags_json", SqlKind::Json),
    col!("slaPausedAt", "sla_paused_at", SqlKind::Timestamp),
    col!("slaRemainingSeconds", "sla_remaining_seconds", SqlKind::Int),
    col!("lastScreenedAt", "last_screened_at", SqlKind::Timestamp),
    col!("resubmissionOfId", "resubmission_of_id", SqlKind::Uuid),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const KYB_DOCUMENTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("joinRequestId", "join_request_id", SqlKind::Uuid),
    col!(
        "subjectType",
        "subject_type",
        SqlKind::Enum("KybSubjectType")
    ),
    col!("subjectId", "subject_id", SqlKind::Text),
    col!("docType", "doc_type", SqlKind::Enum("KybDocumentType")),
    col!("storageKey", "storage_key", SqlKind::Text),
    col!("originalFileName", "original_file_name", SqlKind::Text),
    col!("sha256", "sha256", SqlKind::Text),
    col!("mime", "mime", SqlKind::Text),
    col!("sizeBytes", "size_bytes", SqlKind::Int),
    col!("avStatus", "av_status", SqlKind::Enum("AvStatus")),
    col!("status", "status", SqlKind::Enum("KybDocumentStatus")),
    col!("uploadedById", "uploaded_by", SqlKind::Uuid),
    col!("reviewedById", "reviewed_by", SqlKind::Uuid),
    col!("reviewedAt", "reviewed_at", SqlKind::Timestamp),
    col!("expiresOn", "expires_on", SqlKind::Date),
    col!(
        "rejectionReasonCode",
        "rejection_reason_code",
        SqlKind::Text
    ),
    col!("reviewNotes", "review_notes", SqlKind::Text),
    col!(
        "duplicateJustification",
        "duplicate_justification",
        SqlKind::Text
    ),
    col!("statusChangedAt", "status_changed_at", SqlKind::Timestamp),
    col!(
        "expiryNotice30SentAt",
        "expiry_notice_30_sent_at",
        SqlKind::Timestamp
    ),
    col!(
        "expiryNotice7SentAt",
        "expiry_notice_7_sent_at",
        SqlKind::Timestamp
    ),
    col!("expiredAt", "expired_at", SqlKind::Timestamp),
];

const BENEFICIAL_OWNERS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("fullNameAr", "full_name_ar", SqlKind::Text),
    col!("fullNameEn", "full_name_en", SqlKind::Text),
    col!(
        "nationalIdCiphertext",
        "national_id_ciphertext",
        SqlKind::Text
    ),
    col!("nationalIdHash", "national_id_hash", SqlKind::Text),
    col!("dateOfBirth", "date_of_birth", SqlKind::Date),
    col!("nationality", "nationality", SqlKind::Text),
    col!("ownershipPercent", "ownership_percent", SqlKind::Decimal),
    col!("role", "role", SqlKind::Enum("BeneficialOwnerRole")),
    col!("pepDeclared", "pep_declared", SqlKind::Bool),
    col!(
        "screeningStatus",
        "screening_status",
        SqlKind::Enum("ScreeningStatus")
    ),
    col!("active", "active", SqlKind::Bool),
    col!("validFrom", "valid_from", SqlKind::Timestamp),
    col!("validTo", "valid_to", SqlKind::Timestamp),
];

const GL_ACCOUNTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!(
        "accountType",
        "account_type",
        SqlKind::Enum("GlAccountType")
    ),
    col!("ownerId", "owner_id", SqlKind::Text),
    col!("gatewayId", "gateway_id", SqlKind::Uuid),
    col!("credentialSetId", "credential_set_id", SqlKind::Uuid),
    col!("env", "env", SqlKind::Text),
    col!("currency", "currency", SqlKind::Text),
    col!("shardCount", "shard_count", SqlKind::SmallInt),
    col!("seedKey", "seed_key", SqlKind::Text),
];

const WALLETS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("glAccountId", "gl_account_id", SqlKind::Uuid),
    col!("currency", "currency", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("WalletStatus")),
];

const APPLICATIONS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("name", "name", SqlKind::Text),
    col!(
        "businessUseDescription",
        "business_use_description",
        SqlKind::Text
    ),
    col!(
        "expectedMonthlyVolume",
        "expected_monthly_volume",
        SqlKind::Decimal
    ),
    col!("assignedWalletId", "assigned_wallet_id", SqlKind::Uuid),
    col!("railWhitelist", "rail_whitelist", SqlKind::Json),
    col!(
        "redirectDomainAllowlist",
        "redirect_domain_allowlist",
        SqlKind::Json
    ),
    col!("status", "status", SqlKind::Enum("ApplicationStatus")),
];

const ACCESS_TOKENS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("applicationId", "application_id", SqlKind::Uuid),
    col!("name", "name", SqlKind::Text),
    col!("env", "env", SqlKind::Enum("GatewayEnvironmentType")),
    col!("tokenHash", "token_hash", SqlKind::Text),
    col!("lastFour", "last_four", SqlKind::Text),
    col!("scopes", "scopes", SqlKind::Json),
    col!("ipWhitelistEnabled", "ip_whitelist_enabled", SqlKind::Bool),
    col!("revokedAt", "revoked_at", SqlKind::Timestamp),
    col!("lastUsedAt", "last_used_at", SqlKind::Timestamp),
];

const ACCESS_TOKEN_IPS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("tokenId", "token_id", SqlKind::Uuid),
    col!("cidr", "cidr", SqlKind::Text),
];

const POS_TERMINALS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("applicationId", "application_id", SqlKind::Uuid),
    col!("name", "name", SqlKind::Text),
    col!("location", "location", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("PosStatus")),
];

const POS_SCREENS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("posId", "pos_id", SqlKind::Uuid),
    col!("screenCode", "screen_code", SqlKind::Text),
    col!("authTokenHash", "auth_token_hash", SqlKind::Text),
    col!("realtimeRoomId", "realtime_room_id", SqlKind::Text),
    col!("lastActiveAt", "last_active_at", SqlKind::Timestamp),
];

const COMMISSION_PROFILES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("applicationId", "application_id", SqlKind::Uuid),
    col!("railCode", "rail_code", SqlKind::Text),
    col!("calcType", "calc_type", SqlKind::Enum("CommissionCalcType")),
    col!("flatFee", "flat_fee", SqlKind::Decimal),
    col!("percentageRate", "percentage_rate", SqlKind::Decimal),
    col!("tiersJson", "tiers_json", SqlKind::Json),
    col!("minFee", "min_fee", SqlKind::Decimal),
    col!("maxFee", "max_fee", SqlKind::Decimal),
    col!(
        "feeBearerDefault",
        "fee_bearer_default",
        SqlKind::Enum("FeeBearer")
    ),
    col!("roundingMode", "rounding_mode", SqlKind::Text),
    col!("effectiveFrom", "effective_from", SqlKind::Timestamp),
    col!("effectiveTo", "effective_to", SqlKind::Timestamp),
    col!("version", "version", SqlKind::Int),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
    col!("seedKey", "seed_key", SqlKind::Text),
];

const CREDENTIAL_SETS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayId", "gateway_id", SqlKind::Uuid),
    col!("env", "env", SqlKind::Enum("GatewayEnvironmentType")),
    col!(
        "ownerType",
        "owner_type",
        SqlKind::Enum("CredentialOwnerType")
    ),
    col!("ownerMerchantId", "owner_merchant_id", SqlKind::Uuid),
    col!("externalMerchantId", "external_merchant_id", SqlKind::Text),
    col!(
        "settlementTarget",
        "settlement_target",
        SqlKind::Enum("SettlementTarget")
    ),
    col!("entriesCiphertext", "entries_ciphertext", SqlKind::Json),
    col!("mtlsCertCiphertext", "mtls_cert_ciphertext", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("CredentialStatus")),
    col!("lastVerifiedAt", "last_verified_at", SqlKind::Timestamp),
    col!("expiresAt", "expires_at", SqlKind::Timestamp),
];

const GATEWAY_VERSIONS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayId", "gateway_id", SqlKind::Uuid),
    col!("versionNumber", "version_number", SqlKind::Int),
    col!("snapshotCiphertext", "snapshot_ciphertext", SqlKind::Text),
    col!("contentHash", "content_hash", SqlKind::Text),
    col!("state", "state", SqlKind::Enum("GatewayVersionState")),
    col!("createdById", "created_by", SqlKind::Uuid),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
    col!("changeNote", "change_note", SqlKind::Text),
    col!("rollbackVersionId", "rollback_version_id", SqlKind::Uuid),
];

const GATEWAY_ENVIRONMENTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!("env", "env", SqlKind::Enum("GatewayEnvironmentType")),
    col!("baseUrls", "base_urls", SqlKind::Json),
    col!("allowedHosts", "allowed_hosts", SqlKind::Json),
    col!("inboundIpAllowlist", "inbound_ip_allowlist", SqlKind::Json),
    col!("outboundEgressIps", "outbound_egress_ips", SqlKind::Json),
    col!("enabled", "enabled", SqlKind::Bool),
];

const GATEWAY_AUTHS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!("env", "env", SqlKind::Text),
    col!("method", "method", SqlKind::Enum("AuthMethod")),
    col!("authApply", "auth_apply", SqlKind::Enum("AuthApply")),
    col!("refreshConfigJson", "refresh_config_json", SqlKind::Json),
];

const GATEWAY_SETTINGS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!("amountScale", "amount_scale", SqlKind::Int),
    col!("amountPrecision", "amount_precision", SqlKind::Int),
    col!("amountRounding", "amount_rounding", SqlKind::Text),
    col!("amountFormat", "amount_format", SqlKind::Text),
    col!("referenceFormat", "reference_format", SqlKind::Json),
    col!("sessionTtlSeconds", "session_ttl_seconds", SqlKind::Int),
    col!("otpTtlSeconds", "otp_ttl_seconds", SqlKind::Int),
    col!(
        "otpResendCooldownSeconds",
        "otp_resend_cooldown_seconds",
        SqlKind::Int
    ),
    col!("maxOtpAttempts", "max_otp_attempts", SqlKind::Int),
    col!(
        "supportsStatusCheck",
        "supports_status_check",
        SqlKind::Bool
    ),
    col!(
        "statusCheckMinAgeSeconds",
        "status_check_min_age_seconds",
        SqlKind::Int
    ),
    col!(
        "supportsIdempotencyKey",
        "supports_idempotency_key",
        SqlKind::Bool
    ),
    col!("supportsCancel", "supports_cancel", SqlKind::Bool),
    col!("rateLimitPerSecond", "rate_limit_per_second", SqlKind::Int),
    col!("concurrencyCap", "concurrency_cap", SqlKind::Int),
    col!("timeoutMs", "timeout_ms", SqlKind::Int),
    col!("maxResponseBytes", "max_response_bytes", SqlKind::Int),
    col!("gatewayTimezone", "gateway_timezone", SqlKind::Text),
];

const CONFIRMATION_CHANNELS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!("routeId", "route_id", SqlKind::Uuid),
    col!("type", "type", SqlKind::Enum("ConfirmationChannelType")),
    col!("pathToken", "path_token", SqlKind::Text),
    col!("cryptoProfileId", "crypto_profile_id", SqlKind::Uuid),
    col!(
        "verifyMethod",
        "verify_method",
        SqlKind::Enum("VerifyMethod")
    ),
    col!("signatureHeader", "signature_header", SqlKind::Text),
    col!("timestampSelector", "timestamp_selector", SqlKind::Text),
    col!(
        "timestampToleranceSec",
        "timestamp_tolerance_sec",
        SqlKind::Int
    ),
    col!("ipAllowlist", "ip_allowlist", SqlKind::Json),
    col!("bodyFormat", "body_format", SqlKind::Enum("BodyFormat")),
    col!("correlationSelector", "correlation_selector", SqlKind::Text),
    col!("dedupeKeySelector", "dedupe_key_selector", SqlKind::Text),
    col!("eventMap", "event_map", SqlKind::Json),
    col!("mustInquire", "must_inquire", SqlKind::Bool),
    col!("ackStatus", "ack_status", SqlKind::Int),
    col!("ackBodyTemplate", "ack_body_template", SqlKind::Text),
    col!(
        "executionPlane",
        "execution_plane",
        SqlKind::Enum("GatewayEnvironmentType")
    ),
];

const GATEWAY_VERSION_EVIDENCE: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!("evidenceJson", "evidence_json", SqlKind::Json),
    col!("ranAt", "ran_at", SqlKind::Timestamp),
];

const GATEWAY_HEALTH_SAMPLES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("routeId", "route_id", SqlKind::Uuid),
    col!("windowStart", "window_start", SqlKind::Timestamp),
    col!("definitiveFailures", "definitive_failures", SqlKind::Int),
    col!("ambiguousUnknowns", "ambiguous_unknowns", SqlKind::Int),
    col!("rateLimits429", "rate_limits_429", SqlKind::Int),
    col!("successes", "successes", SqlKind::Int),
    col!("p50Ms", "p50_ms", SqlKind::Int),
    col!("p95Ms", "p95_ms", SqlKind::Int),
    col!("p99Ms", "p99_ms", SqlKind::Int),
];

const STATEMENT_SOURCES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("gatewayId", "gateway_id", SqlKind::Uuid),
    col!("type", "type", SqlKind::Enum("StatementSourceType")),
    col!("scheduleCron", "schedule_cron", SqlKind::Text),
    col!("parserConfig", "parser_config", SqlKind::Json),
    col!("settlementLagDays", "settlement_lag_days", SqlKind::Int),
    col!("dedupeKeyTemplate", "dedupe_key_template", SqlKind::Text),
];

const PAYMENT_LINKS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("key", "key", SqlKind::Text),
    col!("applicationId", "application_id", SqlKind::Uuid),
    col!("walletId", "wallet_id", SqlKind::Uuid),
    col!("env", "env", SqlKind::Enum("GatewayEnvironmentType")),
    col!("amount", "amount", SqlKind::Decimal),
    col!("currency", "currency", SqlKind::Text),
    col!("feeBearer", "fee_bearer", SqlKind::Enum("FeeBearer")),
    col!("splitRatioJson", "split_ratio_json", SqlKind::Json),
    col!("infiniteUse", "infinite_use", SqlKind::Bool),
    col!("useCount", "use_count", SqlKind::Int),
    col!("confirmedCount", "confirmed_count", SqlKind::Int),
    col!("activeLockedCount", "active_locked_count", SqlKind::Int),
    col!("redirectUrl", "redirect_url", SqlKind::Text),
    col!("railWhitelist", "rail_whitelist", SqlKind::Json),
    col!("state", "state", SqlKind::Enum("PaymentLinkState")),
    col!("expiresAt", "expires_at", SqlKind::Timestamp),
];

const ATTEMPT_GROUPS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("linkId", "link_id", SqlKind::Uuid),
    col!("customerFingerprint", "customer_fingerprint", SqlKind::Text),
    col!("successCount", "success_count", SqlKind::Int),
];

const JOURNAL_ENTRIES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("refType", "ref_type", SqlKind::Enum("JournalRefType")),
    col!("refId", "ref_id", SqlKind::Text),
    col!("description", "description", SqlKind::Text),
];

const PAYMENT_ATTEMPTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("reference", "reference", SqlKind::Text),
    col!("idempotencyKey", "idempotency_key", SqlKind::Text),
    col!("linkId", "link_id", SqlKind::Uuid),
    col!("attemptGroupId", "attempt_group_id", SqlKind::Uuid),
    col!("applicationId", "application_id", SqlKind::Uuid),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("railId", "rail_id", SqlKind::Uuid),
    col!("routeId", "route_id", SqlKind::Uuid),
    col!("credentialSetId", "credential_set_id", SqlKind::Uuid),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!(
        "commissionProfileId",
        "commission_profile_id",
        SqlKind::Uuid
    ),
    col!("env", "env", SqlKind::Enum("GatewayEnvironmentType")),
    col!("mode", "mode", SqlKind::Text),
    col!("subMode", "sub_mode", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("AttemptStatus")),
    col!("substatus", "substatus", SqlKind::Text),
    col!("gatewayReference", "gateway_reference", SqlKind::Text),
    col!("providerReference", "provider_reference", SqlKind::Text),
    col!("networkReference", "network_reference", SqlKind::Text),
    col!("requestedAmount", "requested_amount", SqlKind::Decimal),
    col!("surchargeAmount", "surcharge_amount", SqlKind::Decimal),
    col!(
        "totalChargedAmount",
        "total_charged_amount",
        SqlKind::Decimal
    ),
    col!("gatewayAmountWire", "gateway_amount_wire", SqlKind::Text),
    col!("settledAmount", "settled_amount", SqlKind::Decimal),
    col!("gatewayFeeAmount", "gateway_fee_amount", SqlKind::Decimal),
    col!(
        "platformCommissionAmount",
        "platform_commission_amount",
        SqlKind::Decimal
    ),
    col!("netMerchantAmount", "net_merchant_amount", SqlKind::Decimal),
    col!("feeBearer", "fee_bearer", SqlKind::Enum("FeeBearer")),
    col!(
        "settlementTarget",
        "settlement_target",
        SqlKind::Enum("SettlementTarget")
    ),
    col!("currency", "currency", SqlKind::Text),
    col!(
        "customerFieldsMasked",
        "customer_fields_masked",
        SqlKind::Json
    ),
    col!("publicOutputs", "public_outputs", SqlKind::Json),
    col!("contextCiphertext", "context_ciphertext", SqlKind::Text),
    col!("pointOfNoReturn", "point_of_no_return", SqlKind::Bool),
    col!("otpAttempts", "otp_attempts", SqlKind::Int),
    col!("lastOtpSentAt", "last_otp_sent_at", SqlKind::Timestamp),
    col!("clientIp", "client_ip", SqlKind::Text),
    col!("userAgent", "user_agent", SqlKind::Text),
    col!("expiresAt", "expires_at", SqlKind::Timestamp),
    col!("graceExpiresAt", "grace_expires_at", SqlKind::Timestamp),
    col!("nextCheckAt", "next_check_at", SqlKind::Timestamp),
    col!("ledgerEntryId", "ledger_entry_id", SqlKind::Uuid),
    col!("terminalAt", "terminal_at", SqlKind::Timestamp),
];

const ATTEMPT_STEP_LOGS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("attemptId", "attempt_id", SqlKind::Uuid),
    col!("gatewayVersionId", "gateway_version_id", SqlKind::Uuid),
    col!("phase", "phase", SqlKind::Text),
    col!("stepId", "step_id", SqlKind::Uuid),
    col!("stepOrder", "step_order", SqlKind::Int),
    col!(
        "redactedRequestJson",
        "redacted_request_json",
        SqlKind::Json
    ),
    col!(
        "redactedResponseText",
        "redacted_response_text",
        SqlKind::Text
    ),
    col!("httpStatus", "http_status", SqlKind::Int),
    col!("durationMs", "duration_ms", SqlKind::Int),
    col!("outcome", "outcome", SqlKind::Text),
];

const INBOUND_EVENTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("channelId", "channel_id", SqlKind::Uuid),
    col!("gatewayId", "gateway_id", SqlKind::Uuid),
    col!("env", "env", SqlKind::Text),
    col!("rawBodyBytes", "raw_body_bytes", SqlKind::Bytes),
    col!(
        "redactedHeadersJson",
        "redacted_headers_json",
        SqlKind::Json
    ),
    col!("sourceIp", "source_ip", SqlKind::Text),
    col!("verified", "verified", SqlKind::Bool),
    col!("verificationError", "verification_error", SqlKind::Text),
    col!("dedupeKey", "dedupe_key", SqlKind::Text),
    col!("attemptId", "attempt_id", SqlKind::Uuid),
    col!("receivedAt", "received_at", SqlKind::Timestamp),
    col!("processedAt", "processed_at", SqlKind::Timestamp),
    col!("processingResult", "processing_result", SqlKind::Text),
];

const JOURNAL_LINES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("entryId", "entry_id", SqlKind::Uuid),
    col!("glAccountId", "gl_account_id", SqlKind::Uuid),
    col!("direction", "direction", SqlKind::Enum("JournalDirection")),
    col!("amount", "amount", SqlKind::Decimal),
    col!("shardId", "shard_id", SqlKind::SmallInt),
    col!("shardSeq", "shard_seq", SqlKind::BigInt),
];

const RECONCILIATION_RUNS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("statementSourceId", "statement_source_id", SqlKind::Uuid),
    col!("windowStart", "window_start", SqlKind::Timestamp),
    col!("windowEnd", "window_end", SqlKind::Timestamp),
    col!("fileHash", "file_hash", SqlKind::Text),
    col!("statsJson", "stats_json", SqlKind::Json),
    col!("fileName", "file_name", SqlKind::Text),
    col!("ingestedAt", "ingested_at", SqlKind::Timestamp),
];

const RECONCILIATION_ITEMS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("runId", "run_id", SqlKind::Uuid),
    col!("attemptId", "attempt_id", SqlKind::Uuid),
    col!("ourReference", "our_reference", SqlKind::Text),
    col!("providerReference", "provider_reference", SqlKind::Text),
    col!("batchReference", "batch_reference", SqlKind::Text),
    col!("statementAmount", "statement_amount", SqlKind::Decimal),
    col!("statementFee", "statement_fee", SqlKind::Decimal),
    col!("result", "result", SqlKind::Enum("ReconciliationResult")),
    col!("operatorCaseId", "operator_case_id", SqlKind::Text),
];

const DISPUTES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("attemptId", "attempt_id", SqlKind::Uuid),
    col!("gatewayId", "gateway_id", SqlKind::Uuid),
    col!("railId", "rail_id", SqlKind::Uuid),
    col!("externalDisputeRef", "external_dispute_ref", SqlKind::Text),
    col!("source", "source", SqlKind::Enum("DisputeSource")),
    col!("reasonCode", "reason_code", SqlKind::Text),
    col!("amount", "amount", SqlKind::Decimal),
    col!("currency", "currency", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("DisputeStatus")),
    col!("openedAt", "opened_at", SqlKind::Timestamp),
    col!("evidenceDueAt", "evidence_due_at", SqlKind::Timestamp),
    col!("outcomeAt", "outcome_at", SqlKind::Timestamp),
    col!("adjustmentId", "adjustment_id", SqlKind::Uuid),
    col!("evidenceJson", "evidence_json", SqlKind::Json),
];

const CASHOUT_REQUESTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("walletId", "wallet_id", SqlKind::Uuid),
    col!("amount", "amount", SqlKind::Decimal),
    col!(
        "destinationBankJson",
        "destination_bank_json",
        SqlKind::Json
    ),
    col!("state", "state", SqlKind::Enum("CashoutState")),
    col!("adjustmentId", "adjustment_id", SqlKind::Uuid),
];

const AML_SCREENINGS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!(
        "subjectType",
        "subject_type",
        SqlKind::Enum("AmlScreeningSubjectType")
    ),
    col!("subjectId", "subject_id", SqlKind::Text),
    col!("trigger", "trigger", SqlKind::Enum("AmlScreeningTrigger")),
    col!("providerCode", "provider_code", SqlKind::Text),
    col!("providerRequestRef", "provider_request_ref", SqlKind::Text),
    col!("listVersionsJson", "list_versions_json", SqlKind::Json),
    col!("inputHash", "input_hash", SqlKind::Text),
    col!("result", "result", SqlKind::Enum("AmlScreeningResult")),
    col!("matchCount", "match_count", SqlKind::Int),
    col!("highestScore", "highest_score", SqlKind::Decimal),
    col!("requestedAt", "requested_at", SqlKind::Timestamp),
    col!("completedAt", "completed_at", SqlKind::Timestamp),
];

const AML_SCREENING_MATCHES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("screeningId", "screening_id", SqlKind::Uuid),
    col!("listType", "list_type", SqlKind::Enum("AmlMatchListType")),
    col!("listName", "list_name", SqlKind::Text),
    col!("listEntryRef", "list_entry_ref", SqlKind::Text),
    col!("matchedName", "matched_name", SqlKind::Text),
    col!("score", "score", SqlKind::Decimal),
    col!("attributesJson", "attributes_json", SqlKind::Json),
    col!(
        "disposition",
        "disposition",
        SqlKind::Enum("AmlMatchDisposition")
    ),
    col!("dispositionById", "disposition_by", SqlKind::Uuid),
    col!("dispositionNotes", "disposition_notes", SqlKind::Text),
    col!("suppressFuture", "suppress_future", SqlKind::Bool),
    col!("suppressUntil", "suppress_until", SqlKind::Date),
];

const REGULATORY_REPORTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("reportType", "report_type", SqlKind::Enum("ReportingType")),
    col!("authority", "authority", SqlKind::Text),
    col!("subjectType", "subject_type", SqlKind::Text),
    col!("subjectId", "subject_id", SqlKind::Text),
    col!("amlCaseId", "aml_case_id", SqlKind::Uuid),
    col!("periodStart", "period_start", SqlKind::Timestamp),
    col!("periodEnd", "period_end", SqlKind::Timestamp),
    col!("status", "status", SqlKind::Enum("RegulatoryReportStatus")),
    col!("payloadCiphertext", "payload_ciphertext", SqlKind::Text),
    col!("payloadSha256", "payload_sha256", SqlKind::Text),
    col!("submissionRef", "submission_ref", SqlKind::Text),
    col!("submittedAt", "submitted_at", SqlKind::Timestamp),
    col!("confidential", "confidential", SqlKind::Bool),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const OPERATOR_CASES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("attemptId", "attempt_id", SqlKind::Uuid),
    col!(
        "reconciliationItemId",
        "reconciliation_item_id",
        SqlKind::Uuid
    ),
    col!("kind", "kind", SqlKind::Enum("OperatorCaseKind")),
    col!(
        "priority",
        "priority",
        SqlKind::Enum("OperatorCasePriority")
    ),
    col!("slaDueAt", "sla_due_at", SqlKind::Timestamp),
    col!("state", "state", SqlKind::Enum("OperatorCaseState")),
    col!("assigneeUserId", "assignee_user_id", SqlKind::Uuid),
    col!("resolutionNotes", "resolution_notes", SqlKind::Text),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const APPROVAL_REQUESTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("subjectType", "subject_type", SqlKind::Text),
    col!("subjectId", "subject_id", SqlKind::Text),
    col!("payloadDiffJson", "payload_diff_json", SqlKind::Json),
    col!("makerReason", "maker_reason", SqlKind::Text),
    col!("mode", "mode", SqlKind::Enum("ApprovalMode")),
    col!("baseVersion", "base_version", SqlKind::Int),
    col!("expiresAt", "expires_at", SqlKind::Timestamp),
    col!("ratifyDueAt", "ratify_due_at", SqlKind::Timestamp),
    col!("makerUserId", "maker_user_id", SqlKind::Uuid),
    col!("checkerUserId", "checker_user_id", SqlKind::Uuid),
    col!("state", "state", SqlKind::Enum("ApprovalState")),
    col!("rejectionReason", "rejection_reason", SqlKind::Text),
    col!("riskAcceptanceNote", "risk_acceptance_note", SqlKind::Text),
];

const NOTIFICATIONS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("eventId", "event_id", SqlKind::Text),
    col!("recipientUserId", "recipient_user_id", SqlKind::Uuid),
    col!(
        "recipientMerchantId",
        "recipient_merchant_id",
        SqlKind::Uuid
    ),
    col!("addressMasked", "address_masked", SqlKind::Text),
    col!("addressCiphertext", "address_ciphertext", SqlKind::Text),
    col!("templateCode", "template_code", SqlKind::Text),
    col!("channel", "channel", SqlKind::Enum("NotificationChannel")),
    col!("lang", "lang", SqlKind::Enum("NotificationLang")),
    col!("payloadJson", "payload_json", SqlKind::Json),
    col!("status", "status", SqlKind::Enum("NotificationStatus")),
    col!("providerMessageId", "provider_message_id", SqlKind::Text),
    col!("attempts", "attempts", SqlKind::Int),
    col!("nextAttemptAt", "next_attempt_at", SqlKind::Timestamp),
];

const AUDIT_LOG: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("actorId", "actor_id", SqlKind::Uuid),
    col!("role", "role", SqlKind::Text),
    col!("action", "action", SqlKind::Text),
    col!("entityType", "entity_type", SqlKind::Text),
    col!("entityId", "entity_id", SqlKind::Text),
    col!("beforeJson", "before_json", SqlKind::Json),
    col!("afterJson", "after_json", SqlKind::Json),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const DETAIL_CHANGE_LOGS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("actorId", "actor_id", SqlKind::Uuid),
    col!("merchantId", "merchant_id", SqlKind::Uuid),
    col!("entityType", "entity_type", SqlKind::Text),
    col!("entityId", "entity_id", SqlKind::Text),
    col!("fieldName", "field_name", SqlKind::Text),
    col!("oldValue", "old_value", SqlKind::Text),
    col!("newValue", "new_value", SqlKind::Text),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
    col!("source", "source", SqlKind::Enum("DetailChangeSource")),
    col!("requestId", "request_id", SqlKind::Text),
    col!("clientIp", "client_ip", SqlKind::Text),
];

const REPORTING_RULES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("authority", "authority", SqlKind::Text),
    col!("reportType", "report_type", SqlKind::Enum("ReportingType")),
    col!("thresholdAmount", "threshold_amount", SqlKind::Decimal),
    col!("windowSeconds", "window_seconds", SqlKind::Int),
    col!("currency", "currency", SqlKind::Text),
    col!("conditions", "conditions", SqlKind::Json),
    col!("sourceReference", "source_reference", SqlKind::Text),
    col!("status", "status", SqlKind::Enum("ReportingRuleStatus")),
    col!("effectiveFrom", "effective_from", SqlKind::Timestamp),
    col!("effectiveTo", "effective_to", SqlKind::Timestamp),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const PLATFORM_SETTINGS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("key", "key", SqlKind::Text),
    col!("scope", "scope", SqlKind::Text),
    col!("valueJson", "value_json", SqlKind::Json),
    col!("version", "version", SqlKind::Int),
    col!("source", "source", SqlKind::Text),
    col!("effectiveFrom", "effective_from", SqlKind::Timestamp),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const ADJUSTMENTS: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("type", "type", SqlKind::Enum("AdjustmentType")),
    col!("targetGlAccountId", "target_gl_account_id", SqlKind::Uuid),
    col!("sourceAttemptId", "source_attempt_id", SqlKind::Uuid),
    col!("disputeId", "dispute_id", SqlKind::Uuid),
    col!("draftedBySystem", "drafted_by_system", SqlKind::Bool),
    col!("amount", "amount", SqlKind::Decimal),
    col!("reverseCommission", "reverse_commission", SqlKind::Bool),
    col!("reason", "reason", SqlKind::Text),
    col!("externalDisputeRef", "external_dispute_ref", SqlKind::Text),
    col!("providerRefundRef", "provider_refund_ref", SqlKind::Text),
    col!("state", "state", SqlKind::Enum("AdjustmentState")),
    col!("journalEntryId", "journal_entry_id", SqlKind::Uuid),
];

const AML_CASES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!(
        "subjectType",
        "subject_type",
        SqlKind::Enum("AmlSubjectType")
    ),
    col!("subjectId", "subject_id", SqlKind::Text),
    col!("triggerReason", "trigger_reason", SqlKind::Text),
    col!("severity", "severity", SqlKind::Enum("AmlSeverity")),
    col!("severityInputsJson", "severity_inputs_json", SqlKind::Json),
    col!("screeningId", "screening_id", SqlKind::Uuid),
    col!("ruleId", "rule_id", SqlKind::Uuid),
    col!("ruleVersion", "rule_version", SqlKind::Int),
    col!("holdJournalEntryId", "hold_journal_entry_id", SqlKind::Uuid),
    col!("status", "status", SqlKind::Enum("AmlCaseStatus")),
    col!("slaDueAt", "sla_due_at", SqlKind::Timestamp),
    col!("assignedReviewerId", "assigned_reviewer_id", SqlKind::Uuid),
    col!("regulatoryReportId", "regulatory_report_id", SqlKind::Text),
    col!("confidential", "confidential", SqlKind::Bool),
    col!("reviewerNotes", "reviewer_notes", SqlKind::Text),
];

const VELOCITY_RULES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!(
        "scopeType",
        "scope_type",
        SqlKind::Enum("VelocityScopeType")
    ),
    col!("scopeValue", "scope_value", SqlKind::Text),
    col!("windowSeconds", "window_seconds", SqlKind::Int),
    col!("maxCount", "max_count", SqlKind::Int),
    col!("maxAmount", "max_amount", SqlKind::Decimal),
    col!("action", "action", SqlKind::Enum("VelocityAction")),
    col!("active", "active", SqlKind::Bool),
    col!("version", "version", SqlKind::Int),
    col!("effectiveFrom", "effective_from", SqlKind::Timestamp),
    col!("effectiveTo", "effective_to", SqlKind::Timestamp),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

const AML_RULES: &[Column] = &[
    col!("id", "id", SqlKind::Uuid),
    col!("createdAt", "created_at", SqlKind::Timestamp),
    col!("updatedAt", "updated_at", SqlKind::Timestamp),
    col!("code", "code", SqlKind::Text),
    col!("name", "name", SqlKind::Text),
    col!("ruleType", "rule_type", SqlKind::Enum("AmlRuleType")),
    col!("scope", "scope", SqlKind::Json),
    col!("params", "params", SqlKind::Json),
    col!("action", "action", SqlKind::Enum("AmlRuleAction")),
    col!(
        "baseSeverity",
        "base_severity",
        SqlKind::Enum("AmlBaseSeverity")
    ),
    col!("active", "active", SqlKind::Bool),
    col!("version", "version", SqlKind::Int),
    col!("effectiveFrom", "effective_from", SqlKind::Timestamp),
    col!("effectiveTo", "effective_to", SqlKind::Timestamp),
    col!("approvalRequestId", "approval_request_id", SqlKind::Uuid),
];

/// One write step.
#[derive(Debug, Clone, Copy)]
pub struct WriteStep {
    pub collection: &'static str,
    pub spec: TableSpec,
}

macro_rules! step {
    ($collection:literal, $table:literal, $columns:expr) => {
        WriteStep {
            collection: $collection,
            spec: TableSpec {
                table: $table,
                columns: $columns,
            },
        }
    };
}

/// The topological write order (`WRITE_ORDER`), copied from `bulkDataWriter.ts:35-88`.
///
/// `gl_account_shards` is upserted after the journal lines it counts (see [`bulk_write`]); the
/// TypeScript list places it there too.
pub const WRITE_ORDER: &[WriteStep] = &[
    step!("merchants", "merchants", MERCHANTS),
    step!("users", "users", USERS),
    step!("userIdentities", "user_identities", USER_IDENTITIES),
    step!("approvalRequests", "approval_requests", APPROVAL_REQUESTS),
    step!("amlScreenings", "aml_screenings", AML_SCREENINGS),
    step!(
        "amlScreeningMatches",
        "aml_screening_matches",
        AML_SCREENING_MATCHES
    ),
    step!("joinRequests", "join_requests", JOIN_REQUESTS),
    step!("kybDocuments", "kyb_documents", KYB_DOCUMENTS),
    step!("beneficialOwners", "beneficial_owners", BENEFICIAL_OWNERS),
    step!("glAccounts", "gl_accounts", GL_ACCOUNTS),
    step!("wallets", "wallets", WALLETS),
    step!("applications", "applications", APPLICATIONS),
    step!("accessTokens", "access_tokens", ACCESS_TOKENS),
    step!("accessTokenIps", "access_token_ips", ACCESS_TOKEN_IPS),
    step!("posTerminals", "pos_terminals", POS_TERMINALS),
    step!("posScreens", "pos_screens", POS_SCREENS),
    step!(
        "commissionProfiles",
        "commission_profiles",
        COMMISSION_PROFILES
    ),
    step!("credentialSets", "credential_sets", CREDENTIAL_SETS),
    step!("gatewayVersions", "gateway_versions", GATEWAY_VERSIONS),
    step!(
        "gatewayEnvironments",
        "gateway_environments",
        GATEWAY_ENVIRONMENTS
    ),
    step!("gatewayAuths", "gateway_auth", GATEWAY_AUTHS),
    step!("gatewaySettings", "gateway_settings", GATEWAY_SETTINGS),
    step!(
        "confirmationChannels",
        "confirmation_channels",
        CONFIRMATION_CHANNELS
    ),
    step!(
        "gatewayVersionEvidence",
        "gateway_version_evidence",
        GATEWAY_VERSION_EVIDENCE
    ),
    step!(
        "gatewayHealthSamples",
        "gateway_health_samples",
        GATEWAY_HEALTH_SAMPLES
    ),
    step!("statementSources", "statement_sources", STATEMENT_SOURCES),
    step!("paymentLinks", "payment_links", PAYMENT_LINKS),
    step!("attemptGroups", "attempt_groups", ATTEMPT_GROUPS),
    step!("journalEntries", "journal_entries", JOURNAL_ENTRIES),
    step!("paymentAttempts", "payment_attempts", PAYMENT_ATTEMPTS),
    step!("attemptStepLogs", "attempt_step_logs", ATTEMPT_STEP_LOGS),
    step!("inboundEvents", "inbound_events", INBOUND_EVENTS),
    step!("journalLines", "journal_lines", JOURNAL_LINES),
    step!(
        "reconciliationRuns",
        "reconciliation_runs",
        RECONCILIATION_RUNS
    ),
    step!(
        "reconciliationItems",
        "reconciliation_items",
        RECONCILIATION_ITEMS
    ),
    step!("disputes", "disputes", DISPUTES),
    step!("adjustments", "adjustments", ADJUSTMENTS),
    step!("cashoutRequests", "cashout_requests", CASHOUT_REQUESTS),
    step!("amlRules", "aml_rules", AML_RULES),
    step!("amlCases", "aml_cases", AML_CASES),
    step!(
        "regulatoryReports",
        "regulatory_reports",
        REGULATORY_REPORTS
    ),
    step!("operatorCases", "operator_cases", OPERATOR_CASES),
    step!("notifications", "notifications", NOTIFICATIONS),
    step!("auditLogs", "audit_log", AUDIT_LOG),
    step!("detailChangeLogs", "detail_change_logs", DETAIL_CHANGE_LOGS),
    step!("velocityRules", "velocity_rules", VELOCITY_RULES),
    step!("reportingRules", "reporting_rules", REPORTING_RULES),
    step!("platformSettings", "platform_settings", PLATFORM_SETTINGS),
];

/// A written table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableWriteReport {
    pub model: String,
    pub rows: u64,
}

/// A prepared bind value.
enum Prepared {
    Uuid(Option<Uuid>),
    Text(Option<String>),
    Enum(Option<String>),
    Json(Option<serde_json::Value>),
    Decimal(Option<Decimal>),
    Bool(Option<bool>),
    Int(Option<i32>),
    SmallInt(Option<i16>),
    BigInt(Option<i64>),
    Timestamp(Option<NaiveDateTime>),
    Date(Option<NaiveDate>),
    TextArray(Option<Vec<String>>),
    Bytes(Option<Vec<u8>>),
}

fn error(row: &Row, column: &Column, detail: &str) -> SyntheticSeedError {
    SyntheticSeedError::generation(format!(
        "{} row {} column {} ({detail})",
        column.field,
        row.id().unwrap_or("?"),
        column.column
    ))
}

fn prepare_value(row: &Row, column: &Column) -> Result<Prepared, SyntheticSeedError> {
    let Some(field) = row.get(column.field) else {
        return Err(error(row, column, "the dataset row is missing this field"));
    };
    match (column.kind, field) {
        (SqlKind::Uuid, Field::Null) => Ok(Prepared::Uuid(None)),
        (SqlKind::Uuid, Field::Text(value)) => Uuid::parse_str(value)
            .map(|parsed| Prepared::Uuid(Some(parsed)))
            .map_err(|_| error(row, column, "invalid uuid")),
        (SqlKind::Text, Field::Null) => Ok(Prepared::Text(None)),
        (SqlKind::Text, Field::Text(value)) => Ok(Prepared::Text(Some(value.clone()))),
        (SqlKind::Enum(_), Field::Null) => Ok(Prepared::Enum(None)),
        (SqlKind::Enum(_), Field::Text(value)) => Ok(Prepared::Enum(Some(value.clone()))),
        (SqlKind::Json, Field::Null) => Ok(Prepared::Json(None)),
        (SqlKind::Json, Field::Json(value)) => Ok(Prepared::Json(Some(value.clone()))),
        (SqlKind::Decimal, Field::Null) => Ok(Prepared::Decimal(None)),
        (SqlKind::Decimal, Field::Decimal(value)) => Ok(Prepared::Decimal(Some(*value))),
        (SqlKind::Decimal, Field::Text(value)) => Decimal::from_str_exact(value.trim())
            .map(|parsed| Prepared::Decimal(Some(parsed)))
            .map_err(|_| error(row, column, "invalid decimal")),
        (SqlKind::Bool, Field::Null) => Ok(Prepared::Bool(None)),
        (SqlKind::Bool, Field::Bool(value)) => Ok(Prepared::Bool(Some(*value))),
        (SqlKind::Int, Field::Null) => Ok(Prepared::Int(None)),
        (SqlKind::Int, Field::Int(value)) => i32::try_from(*value)
            .map(|parsed| Prepared::Int(Some(parsed)))
            .map_err(|_| error(row, column, "integer out of range")),
        (SqlKind::SmallInt, Field::Null) => Ok(Prepared::SmallInt(None)),
        (SqlKind::SmallInt, Field::Int(value)) => i16::try_from(*value)
            .map(|parsed| Prepared::SmallInt(Some(parsed)))
            .map_err(|_| error(row, column, "smallint out of range")),
        (SqlKind::BigInt, Field::Null) => Ok(Prepared::BigInt(None)),
        (SqlKind::BigInt, Field::Int(value)) => Ok(Prepared::BigInt(Some(*value))),
        (SqlKind::Timestamp, Field::Null) => Ok(Prepared::Timestamp(None)),
        (SqlKind::Timestamp, Field::Time(value)) => Ok(Prepared::Timestamp(Some(*value))),
        (SqlKind::Date, Field::Null) => Ok(Prepared::Date(None)),
        (SqlKind::Date, Field::Date(value)) => Ok(Prepared::Date(Some(*value))),
        (SqlKind::Date, Field::Time(value)) => Ok(Prepared::Date(Some(value.date()))),
        (SqlKind::TextArray, Field::Null) => Ok(Prepared::TextArray(None)),
        (SqlKind::TextArray, Field::TextArray(value)) => {
            Ok(Prepared::TextArray(Some(value.clone())))
        }
        (SqlKind::TextArray, Field::Json(serde_json::Value::Array(values))) => {
            let strings: Vec<String> = values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect();
            Ok(Prepared::TextArray(Some(strings)))
        }
        (SqlKind::Bytes, Field::Null) => Ok(Prepared::Bytes(None)),
        (SqlKind::Bytes, Field::Bytes(value)) => Ok(Prepared::Bytes(Some(value.clone()))),
        _ => Err(error(
            row,
            column,
            "field type does not match the column kind",
        )),
    }
}

fn bind_value<'q>(
    query: Query<'q, Postgres, PgArguments>,
    value: &Prepared,
) -> Query<'q, Postgres, PgArguments> {
    match value {
        Prepared::Uuid(value) => query.bind(*value),
        Prepared::Text(value) => query.bind(value.clone()),
        Prepared::Enum(value) => query.bind(value.clone()),
        Prepared::Json(value) => query.bind(value.clone()),
        Prepared::Decimal(value) => query.bind(*value),
        Prepared::Bool(value) => query.bind(*value),
        Prepared::Int(value) => query.bind(*value),
        Prepared::SmallInt(value) => query.bind(*value),
        Prepared::BigInt(value) => query.bind(*value),
        Prepared::Timestamp(value) => query.bind(*value),
        Prepared::Date(value) => query.bind(*value),
        Prepared::TextArray(value) => query.bind(value.clone()),
        Prepared::Bytes(value) => query.bind(value.clone()),
    }
}

fn insert_sql(spec: &TableSpec, row_count: usize) -> String {
    let mut sql = format!("INSERT INTO \"{}\" (", spec.table);
    for (index, column) in spec.columns.iter().enumerate() {
        if index > 0 {
            sql.push_str(", ");
        }
        sql.push('"');
        sql.push_str(column.column);
        sql.push('"');
    }
    sql.push_str(") VALUES ");
    let mut parameter = 1_usize;
    for row in 0..row_count {
        if row > 0 {
            sql.push_str(", ");
        }
        sql.push('(');
        for (index, column) in spec.columns.iter().enumerate() {
            if index > 0 {
                sql.push_str(", ");
            }
            sql.push('$');
            sql.push_str(&parameter.to_string());
            if let SqlKind::Enum(name) = column.kind {
                sql.push_str("::\"");
                sql.push_str(name);
                sql.push('"');
            }
            parameter += 1;
        }
        sql.push(')');
    }
    sql.push_str(" ON CONFLICT DO NOTHING");
    sql
}

/// Inserts one table in chunks.
async fn insert_table(
    pool: &PgPool,
    step: &WriteStep,
    rows: &[Row],
) -> Result<u64, SyntheticSeedError> {
    let mut prepared: Vec<Vec<Prepared>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut values = Vec::with_capacity(step.spec.columns.len());
        for column in step.spec.columns {
            values.push(prepare_value(row, column)?);
        }
        prepared.push(values);
    }
    let mut written = 0_u64;
    // `journal_lines` carries the deferred `journal_entry_balanced` constraint trigger (v48).
    // A 250-row chunk can end in the middle of a multi-line entry, and the trigger would fire at
    // that chunk's implicit commit with the rest of the entry still unwritten. Keep every chunk of
    // this table in one transaction so the trigger sees all lines of every entry.
    let mut lines_tx = if step.spec.table == "journal_lines" {
        Some(pool.begin().await?)
    } else {
        None
    };
    for chunk in prepared.chunks(250) {
        let sql = insert_sql(&step.spec, chunk.len());
        let mut query = sqlx::query(AssertSqlSafe(sql.clone()));
        for values in chunk {
            for value in values {
                query = bind_value(query, value);
            }
        }
        let result = match lines_tx.as_mut() {
            Some(transaction) => query.execute(&mut **transaction).await?,
            None => query.execute(pool).await?,
        };
        written += result.rows_affected();
    }
    if let Some(transaction) = lines_tx {
        transaction.commit().await?;
    }
    Ok(written)
}

async fn upsert_shards(pool: &PgPool, rows: &[Row]) -> Result<u64, SyntheticSeedError> {
    let mut written = 0_u64;
    for chunk in rows.chunks(2_500) {
        let mut account_ids: Vec<Uuid> = Vec::with_capacity(chunk.len());
        let mut shard_ids: Vec<i16> = Vec::with_capacity(chunk.len());
        let mut balances: Vec<Decimal> = Vec::with_capacity(chunk.len());
        let mut sequences: Vec<i64> = Vec::with_capacity(chunk.len());
        let mut updated: Vec<chrono::DateTime<Utc>> = Vec::with_capacity(chunk.len());
        for row in chunk {
            let account = row
                .text("glAccountId")
                .ok_or_else(|| SyntheticSeedError::generation("shard row has no glAccountId"))?;
            account_ids.push(Uuid::parse_str(account).map_err(|_| {
                SyntheticSeedError::generation("shard row has an invalid glAccountId")
            })?);
            shard_ids.push(
                row.int("shardId")
                    .and_then(|value| i16::try_from(value).ok())
                    .ok_or_else(|| {
                        SyntheticSeedError::generation("shard row has an invalid shardId")
                    })?,
            );
            balances.push(row.amount("currentBalance").unwrap_or_default());
            sequences.push(row.int("lineSeq").unwrap_or(0));
            updated.push(
                row.time("updatedAt")
                    .map(|value| value.and_utc())
                    .unwrap_or_else(Utc::now),
            );
        }
        let result = sqlx::query(
            r#"INSERT INTO "gl_account_shards" ("gl_account_id", "shard_id", "current_balance", "line_seq", "updated_at")
               SELECT t.gl_account_id, t.shard_id, t.current_balance, t.line_seq, t.updated_at
               FROM unnest($1::uuid[], $2::smallint[], $3::numeric(18,4)[], $4::bigint[], $5::timestamptz[]) AS t(gl_account_id, shard_id, current_balance, line_seq, updated_at)
               ON CONFLICT ("gl_account_id", "shard_id") DO UPDATE
                 SET "current_balance" = EXCLUDED."current_balance", "line_seq" = EXCLUDED."line_seq", "updated_at" = EXCLUDED."updated_at""#,
        )
        .bind(&account_ids)
        .bind(&shard_ids)
        .bind(&balances)
        .bind(&sequences)
        .bind(&updated)
        .execute(pool)
        .await?;
        written += result.rows_affected();
    }
    Ok(written)
}

async fn upsert_checkpoints(pool: &PgPool, ctx: &SeederContext) -> Result<u64, SyntheticSeedError> {
    let values: Vec<_> = ctx.checkpoints.values().collect();
    let mut written = 0_u64;
    for chunk in values.chunks(2_500) {
        let mut account_ids: Vec<Uuid> = Vec::with_capacity(chunk.len());
        let mut shard_ids: Vec<i16> = Vec::with_capacity(chunk.len());
        let mut balances: Vec<Decimal> = Vec::with_capacity(chunk.len());
        let mut sequences: Vec<i64> = Vec::with_capacity(chunk.len());
        let mut at: Vec<chrono::DateTime<Utc>> = Vec::with_capacity(chunk.len());
        for checkpoint in chunk {
            account_ids.push(Uuid::parse_str(&checkpoint.gl_account_id).map_err(|_| {
                SyntheticSeedError::generation("checkpoint has an invalid glAccountId")
            })?);
            shard_ids.push(checkpoint.shard_id);
            balances.push(checkpoint.balance);
            sequences.push(checkpoint.seq);
            at.push(checkpoint.at.and_utc());
        }
        let result = sqlx::query(
            r#"INSERT INTO "gl_shard_checkpoints" ("gl_account_id", "shard_id", "checkpoint_balance", "checkpoint_seq", "checkpoint_at", "verified_at", "status")
               SELECT t.gl_account_id, t.shard_id, t.balance, t.seq, t.at, t.at, 'OK'
               FROM unnest($1::uuid[], $2::smallint[], $3::numeric(18,4)[], $4::bigint[], $5::timestamptz[]) AS t(gl_account_id, shard_id, balance, seq, at)
               ON CONFLICT ("gl_account_id", "shard_id") DO UPDATE
                 SET "checkpoint_balance" = EXCLUDED."checkpoint_balance", "checkpoint_seq" = EXCLUDED."checkpoint_seq",
                     "checkpoint_at" = EXCLUDED."checkpoint_at", "verified_at" = EXCLUDED."verified_at", "status" = 'OK',
                     "failure_kind" = NULL, "consecutive_failures" = 0, "last_failure_at" = NULL"#,
        )
        .bind(&account_ids)
        .bind(&shard_ids)
        .bind(&balances)
        .bind(&sequences)
        .bind(&at)
        .execute(pool)
        .await?;
        written += result.rows_affected();
    }
    Ok(written)
}

/// Writes the whole dataset in FK order (`bulkDataWriter`).
pub async fn bulk_write(
    pool: &PgPool,
    ctx: &SeederContext,
    verbose: bool,
) -> Result<Vec<TableWriteReport>, SyntheticSeedError> {
    let mut report = Vec::new();
    let mut written_tables: BTreeSet<&'static str> = BTreeSet::new();
    for step in WRITE_ORDER {
        let rows = ctx
            .dataset
            .collection(step.collection)
            .cloned()
            .unwrap_or_default();
        if rows.is_empty() {
            continue;
        }
        let written = insert_table(pool, step, &rows).await?;
        written_tables.insert(step.collection);
        report.push(TableWriteReport {
            model: step.spec.table.to_string(),
            rows: written,
        });
        if verbose {
            tracing::info!(
                table = step.spec.table,
                rows = written,
                "synthetic seeder wrote table"
            );
        }
    }
    let shards = ctx.dataset.gl_account_shards.clone();
    if !shards.is_empty() {
        let written = upsert_shards(pool, &shards).await?;
        report.push(TableWriteReport {
            model: "gl_account_shards".to_string(),
            rows: written,
        });
        if verbose {
            tracing::info!(rows = written, "synthetic seeder wrote shard balances");
        }
    }
    if !ctx.checkpoints.is_empty() {
        let written = upsert_checkpoints(pool, ctx).await?;
        report.push(TableWriteReport {
            model: "gl_shard_checkpoints".to_string(),
            rows: written,
        });
        if verbose {
            tracing::info!(rows = written, "synthetic seeder wrote shard checkpoints");
        }
    }
    // A collection with rows but no write spec would silently disappear; fail loudly instead.
    for (name, rows) in ctx.dataset.collections() {
        if !rows.is_empty() && name != "glAccountShards" && !written_tables.contains(name) {
            return Err(SyntheticSeedError::generation(format!(
                "collection '{name}' has {} rows but no bulk-write spec; add it to WRITE_ORDER",
                rows.len()
            )));
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn write_order_puts_parents_before_children() {
        let position = |collection: &str| {
            WRITE_ORDER
                .iter()
                .position(|step| step.collection == collection)
                .expect("collection in write order")
        };
        assert!(position("merchants") < position("users"));
        assert!(position("glAccounts") < position("wallets"));
        assert!(position("wallets") < position("applications"));
        assert!(position("applications") < position("accessTokens"));
        assert!(position("journalEntries") < position("paymentAttempts"));
        assert!(position("paymentAttempts") < position("journalLines"));
        // The generator 06-09 order: approvals before their subjects, disputes before adjustments,
        // items before operator cases, and the audit log after everything that writes to it.
        assert!(position("approvalRequests") < position("joinRequests"));
        assert!(position("amlScreenings") < position("joinRequests"));
        assert!(position("amlRules") < position("amlCases"));
        assert!(position("journalLines") < position("reconciliationRuns"));
        assert!(position("reconciliationItems") < position("operatorCases"));
        assert!(position("disputes") < position("adjustments"));
        assert!(position("adjustments") < position("cashoutRequests"));
        assert!(position("amlCases") < position("regulatoryReports"));
        assert!(position("operatorCases") < position("auditLogs"));
    }

    #[test]
    fn every_write_order_table_has_unique_columns() {
        for step in WRITE_ORDER {
            let mut seen = BTreeSet::new();
            for column in step.spec.columns {
                assert!(
                    seen.insert(column.column),
                    "duplicate column {} in {}",
                    column.column,
                    step.spec.table
                );
                assert!(
                    column.column.chars().all(|character| {
                        character.is_ascii_lowercase()
                            || character == '_'
                            || character.is_ascii_digit()
                    }),
                    "column {} is not snake_case",
                    column.column
                );
            }
        }
    }

    #[test]
    fn a_missing_field_is_a_typed_error() {
        let row = Row::new().set("id", "00000000-0000-7000-8000-000000000001");
        let result = prepare_value(
            &row,
            &Column {
                field: "email",
                column: "email",
                kind: SqlKind::Text,
            },
        );
        assert!(result.is_err());
    }

    #[test]
    fn enum_and_decimal_values_are_prepared() {
        let row = Row::new()
            .set("id", "00000000-0000-7000-8000-000000000001")
            .set("status", "ACTIVE")
            .set("amount", "12.3456");
        let status = prepare_value(
            &row,
            &Column {
                field: "status",
                column: "status",
                kind: SqlKind::Enum("UserStatus"),
            },
        )
        .expect("enum");
        assert!(matches!(status, Prepared::Enum(Some(value)) if value == "ACTIVE"));
        let amount = prepare_value(
            &row,
            &Column {
                field: "amount",
                column: "amount",
                kind: SqlKind::Decimal,
            },
        )
        .expect("decimal");
        assert!(
            matches!(amount, Prepared::Decimal(Some(value)) if value == Decimal::from_str_exact("12.3456").expect("decimal"))
        );
    }
}
