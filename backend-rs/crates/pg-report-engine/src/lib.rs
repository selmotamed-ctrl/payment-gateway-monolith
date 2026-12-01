//! Report engine SDK core: spec model, normalisation, limits, diagnostics, canonical hashing,
//! decimal transforms, SQL compilation, the read-only executor, the transform pipeline, the
//! database-free Studio preview, compatibility classification, PII/authority inference and the
//! Layer 1-3 verifier.
//!
//! Port of `core-back/lib/reportEngineSdk/{version,specHash,types,compiler,runtime,preview,
//! compatibility,verifier}/**` (chapter 2 §29, task P8-T01).
//!
//! Parity notes (chapter 2 §29 — released artefacts):
//! - [`REPORT_ENGINE_VERSION`] and the other contract versions are copied verbatim.
//! - [`spec_hash`] reimplements the SDK's canonical JSON (recursively sorted keys, UTF-16 code-unit
//!   order) and SHA-256 **locally**: this crate's manifest has neither `sha2` nor `pg-types`, and
//!   agents may not edit the workspace manifest. The digest is checked against the NIST vectors and
//!   matches `createHash("sha256")` byte for byte; swap in `sha2` when the coordinator adds it.
//! - The typed [`ReportSpec`] is a lossless *view*: unknown members stay in `extra`, so the
//!   persisted `spec_json` remains the source of truth and never passes through this struct on
//!   write. `spec_version` is exposed as `version`.
//! - Transforms use `bigdecimal` at decimal.js precision 40 / HALF_UP; every emitted value matches
//!   decimal.js `toFixed()` (plain notation, trailing zeros trimmed).
//! - [`query`] emits exactly one parameterised `SELECT` per dataset and binds every value;
//!   [`runtime`] opens a `REPEATABLE READ READ ONLY` transaction with the TS `SET LOCAL` settings
//!   and blocks every mutation/DDL token before a connection is acquired.
//!
//! The read-only driver is injected (`runtime::ReadOnlyConnector`/`ReadOnlySession`) because the
//! crate manifest has no `sqlx`; see the module docs for the thin adapter contract.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod assets;
pub mod authority;
pub mod chrome;
pub mod compatibility;
pub mod decimal;
pub mod diagnostics;
pub mod executor;
pub mod host;
pub mod inputs;
pub mod limits;
pub mod pg_driver;
pub mod preview;
pub mod query;
pub mod runtime;
pub mod sha256;
pub mod spec;
pub mod spec_hash;
pub mod sql;
pub mod time;
pub mod transcript;
pub mod transform;
pub mod verifier;
pub mod version;

pub use assets::{
    sign_report_asset_url, verify_report_asset_signature, AssetError, AssetStore, NoAssets,
    ScheduledReportDeliveryPayload, StoredAsset,
};
pub use authority::{
    collect_referenced_columns, infer_authorities, infer_authorities_with_override,
    is_reportable_model, AuthorityInference, AuthorityMode, Catalog, CatalogColumn, CatalogKeyPair,
    CatalogModel, CatalogRelation, ConflictDetail, ConflictRule, ConflictStatus, Domain,
    EffectiveAccessPolicy, MerchantScopable, ReferencedColumn, SecurityOverride, Sensitivity,
    NON_REPORTABLE_MODELS,
};
pub use chrome::{
    chrome_asset_key_collisions, chrome_has_errors, chrome_override_dependency,
    chrome_required_assets, chrome_verification_diagnostics, html_template_tokens, inline_chrome,
    normalize_chrome_spec, report_chrome_dependency, resolve_chrome, ChromeAsset, ChromeDependency,
    ChromeHealth, ChromeRegistryEntry, ChromeRegistryState, ChromeScope, ChromeSelectionOverride,
    ChromeType, ResolvedChrome, CHROME_IMAGE_MIME_TYPES, CHROME_VARIABLES,
};
pub use compatibility::{
    classify_stored_report_spec, classify_stored_report_spec_json, compatibility, Compatibility,
    CompatibilityIssue, ReasonCode, ReportCompatibility, StoredSpecInput,
};
pub use decimal::{
    apply_formula, compare_columns, compare_field, decimal_string, divide_to, parse_decimal,
    parse_decimal_str, percentage_share, round_decimal, safe_divide, sum_column, variance_bps,
    CompareOutcome, RoundMode,
};
pub use diagnostics::{codes, ReportDiagnostic, Severity};
pub use executor::{
    build_chrome_variables, has_confidential_aml_access, ExecuteRequest, ExecutionActor,
    ExecutionError, ExecutionHost, ExecutionMode, ExecutionOptions, ExecutionResult,
    MerchantViolation, PreparedDataset, PreparedExecution, ReportActor, ReportExecutor,
    DATASET_CONCURRENCY_LIMIT,
};
pub use host::{
    build_report_repair_prompt, contract_versions, merchant_safe_spec, parse_domain,
    parse_sensitivity, GlobalLimits, HostSnapshot, MerchantLimits, ReportHost, STAFF_AUTHORITIES,
    STAFF_ROLES,
};
pub use inputs::{resolve_input_defaults, synthesize_default_inputs, validate_inputs, InputError};
pub use limits::{
    is_identifier, MAX_DATASETS, MAX_DATASET_ROWS, MAX_GROUP_BY, MAX_INPUTS, MAX_JOINS,
    MAX_ORDER_BY, MAX_REQUIRED_ASSETS, MAX_SECTIONS, MAX_SELECT_FIELDS, MAX_TRANSFORMS,
    MAX_WINDOW_FIELDS,
};
pub use pg_driver::{
    PostgresPoolConnector, DEFAULT_ACQUIRE_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_CONNECTIONS,
    REPORT_READONLY_APPLICATION_NAME,
};
pub use preview::{build_mock_execution, section_has_renderable_content, MockPreviewRequest};
pub use query::{
    compile_dataset_query, dataset_limit, is_minor_unit_column, CompiledQuery, CompilerOptions,
    MerchantScope, DEFAULT_CURRENCY_MINOR_UNIT_SCALE, DEFAULT_DATASET_LIMIT,
};
pub use runtime::{
    partition_parent_of, summarize_explain_plan, DatabaseError, DatabaseErrorKind,
    ExplainPlanSummary, PlanOptions, PostgresReadOnlyExecutor, PostgresReadOnlyOptions,
    QueryOutcome, ReadOnlyConnector, ReadOnlyDatabasePort, ReadOnlyQuery, ReadOnlyResult,
    ReadOnlySession, SeqScanNode,
};
pub use spec::{
    normalize_spec, AudienceScope, ChromeMode, ChromeSelection, DatasetSpec, Formula, InputSpec,
    ReportMeta, ReportSpec, RequiredAsset, SectionSpec, SectionType, SuggestedAccess,
    TransformOperation, TransformSpec, SPEC_KIND,
};
pub use spec_hash::{canonical_json, spec_hash, spec_hash_from_str};
pub use sql::{
    assert_pure_select_sql, contains_forbidden_sql_token, escape_like_pattern, is_safe_identifier,
    quote_ident, BindValue, CompileError, Row, SqlBind, SqlTypeHint,
};
pub use time::{
    date_only_from_epoch_ms, iso_from_epoch_ms, now_epoch_ms, parse_iso_epoch_ms, Preset,
};
pub use transcript::{
    build_admin_transcript, build_chrome_authoring_transcript, build_chrome_migration_prompt,
    build_merchant_report_authoring_transcript,
    build_released_merchant_report_authoring_transcript, build_report_authoring_transcript,
    build_report_migration_prompt, find_migration_guide, input_types, js_slice,
    limits as transcript_limits, merchant_snapshot, parse_domain_filter, parse_model_filter,
    snapshot_generated_at, ChromeTranscriptOptions, MandatoryFilter, MigrationCompatibility,
    MigrationIssue, MigrationPromptInput, MigrationSubject, ReportEngineMigrationGuide,
    ReportTranscriptOptions, TranscriptCatalog, TranscriptCatalogError, TranscriptColumn,
    TranscriptModel, TranscriptRequest, TranscriptResult, AUTOCOMPLETE_SOURCE_KEYS,
    MERCHANT_REPORT_AUTOCOMPLETE_SOURCE_KEYS, REPORT_ENGINE_MIGRATION_GUIDES,
    TRANSCRIPT_ALLOWED_DOMAINS, TRANSCRIPT_BRIEF_MAX_UNITS,
};
pub use transform::{
    execute_transform_pipeline, match_key_of, DatasetMap, FlagMap, OrderedMap, TextMap,
    TransformError,
};
pub use verifier::{
    diagnostic_codes, has_errors, validate_merchant_scope, validate_query_safety, validate_spec,
    validate_spec_defaults, verify_merchant_scope, MerchantScopeViolation, VerificationOptions,
};
pub use version::{
    is_supported_chrome_spec_version, is_supported_engine_version,
    is_supported_report_spec_version, major_version_of, REPORT_CHROME_SPEC_VERSION,
    REPORT_CHROME_TRANSCRIPT_VERSION, REPORT_ENGINE_VERSION, REPORT_ENGINE_VERSION_MAJOR,
    REPORT_SPEC_VERSION, REPORT_TRANSCRIPT_VERSION, SUPPORTED_REPORT_CHROME_SPEC_VERSIONS,
    SUPPORTED_REPORT_ENGINE_MAJORS, SUPPORTED_REPORT_SPEC_VERSIONS,
};
