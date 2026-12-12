//! The read-only report executor.
//!
//! Port of `executeReport` in `core-back/lib/reportEngineSdk/index.ts`: input resolution, the
//! confidential-AML gate, dataset compilation/execution, merchant-scope self-validation, PII
//! redaction, comparison-asset loading, the transform pipeline, chrome variables and the
//! `verificationSha256` content hash.
//!
//! Concurrency: the TS engine runs datasets with `mapWithConcurrency(..., 4, ...)` and then inserts
//! the results **in spec order**, so the bundle is identical whether the datasets run in parallel or
//! one by one; `servedByNode` is the last dataset's label. [`ReportExecutor::execute`] runs them
//! sequentially (this crate has no async runtime dependency), and
//! [`ReportExecutor::prepare`] + [`ReportExecutor::finish`] let the route drive its own pool with a
//! four-way limit when it wants the wall-clock benefit.
//!
//! `MOCK` mode (the Studio preview) is database-free: it generates typed rows from the dataset AST,
//! runs the real transform pipeline over them and reports `mock-preview` as the serving node.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{Map, Value};

use crate::assets::{self, AssetError, AssetStore, NoAssets, StoredAsset};
use crate::authority::{infer_authorities, Catalog, Sensitivity};
use crate::diagnostics::{codes, ReportDiagnostic, LAYER_EXECUTION};
use crate::inputs::{self, InputError};
use crate::query::{compile_dataset_query, dataset_limit, CompilerOptions, MerchantScope};
use crate::runtime::{DatabaseError, ReadOnlyDatabasePort, ReadOnlyQuery, ReadOnlyResult};
use crate::sha256;
use crate::spec::{DatasetSpec, ReportSpec, SectionSpec};
use crate::sql::{js_slice_last_utf16, js_slice_utf16, js_string_of, CompileError, Row};
use crate::time;
use crate::transform::{execute_transform_pipeline, DatasetMap, FlagMap, TextMap, TransformError};
use crate::version::{REPORT_ENGINE_VERSION, REPORT_SPEC_VERSION};

/// The authenticated principal (`ReportActorContext`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReportActor {
    /// `userId`.
    pub user_id: String,
    /// `email`.
    pub email: Option<String>,
    /// `role`.
    pub role: String,
    /// `authorities`.
    pub authorities: Vec<String>,
}

impl ReportActor {
    /// A principal with an id and role.
    #[must_use]
    pub fn new(user_id: impl Into<String>, role: impl Into<String>) -> Self {
        Self {
            user_id: user_id.into(),
            email: None,
            role: role.into(),
            authorities: Vec::new(),
        }
    }

    /// Sets the e-mail.
    #[must_use]
    pub fn with_email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Sets the authorities.
    #[must_use]
    pub fn with_authorities<S: Into<String>>(
        mut self,
        authorities: impl IntoIterator<Item = S>,
    ) -> Self {
        self.authorities = authorities.into_iter().map(Into::into).collect();
        self
    }
}

/// `hasConfidentialAmlAccess`.
#[must_use]
pub fn has_confidential_aml_access(actor: &ReportActor) -> bool {
    let role = actor.role.to_uppercase();
    role == "COMPLIANCE"
        || role == "MLRO"
        || (actor
            .authorities
            .iter()
            .any(|authority| authority == "aml:read")
            && actor
                .authorities
                .iter()
                .any(|authority| authority == "compliance:read"))
}

/// The host values the executor needs (`ReportEngineHostConfig` minus the ports).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionHost {
    /// `institutionName`.
    pub institution_name: String,
    /// `defaultCurrency`.
    pub default_currency: String,
    /// `defaultCurrencyMinorUnitScale`.
    pub default_currency_minor_unit_scale: u32,
    /// `engineVersion`.
    pub engine_version: String,
    /// `REPORT_SPEC_VERSION`.
    pub report_spec_version: String,
    /// `globalLimits.maxRowsPerDataset`.
    pub max_rows_per_dataset: u32,
    /// `globalLimits.maxQueryTimeoutMs`.
    pub max_query_timeout_ms: u32,
    /// `piiUnmaskAuthorities` (default `["security:write"]`).
    pub pii_unmask_authorities: Vec<String>,
}

impl ExecutionHost {
    /// A host with the released engine/spec versions and the financial defaults.
    #[must_use]
    pub fn new(institution_name: impl Into<String>, default_currency: impl Into<String>) -> Self {
        Self {
            institution_name: institution_name.into(),
            default_currency: default_currency.into(),
            default_currency_minor_unit_scale: crate::query::DEFAULT_CURRENCY_MINOR_UNIT_SCALE,
            engine_version: REPORT_ENGINE_VERSION.to_owned(),
            report_spec_version: REPORT_SPEC_VERSION.to_owned(),
            max_rows_per_dataset: crate::query::DEFAULT_MAX_ROWS_PER_DATASET,
            max_query_timeout_ms: 15_000,
            pii_unmask_authorities: vec!["security:write".to_owned()],
        }
    }

    /// Sets the query timeout.
    #[must_use]
    pub fn with_max_query_timeout_ms(mut self, timeout_ms: u32) -> Self {
        self.max_query_timeout_ms = timeout_ms;
        self
    }

    /// Sets the row cap.
    #[must_use]
    pub fn with_max_rows_per_dataset(mut self, rows: u32) -> Self {
        self.max_rows_per_dataset = rows;
        self
    }

    /// Sets the minor-unit scale.
    #[must_use]
    pub fn with_minor_unit_scale(mut self, scale: u32) -> Self {
        self.default_currency_minor_unit_scale = scale;
        self
    }

    /// Replaces the PII unmask authorities.
    #[must_use]
    pub fn with_pii_unmask_authorities<S: Into<String>>(
        mut self,
        authorities: impl IntoIterator<Item = S>,
    ) -> Self {
        self.pii_unmask_authorities = authorities.into_iter().map(Into::into).collect();
        self
    }
}

impl Default for ExecutionHost {
    fn default() -> Self {
        Self::new("", "LYD")
    }
}

/// Execution mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExecutionMode {
    /// Reads the database (or the supplied read-only port).
    #[default]
    Live,
    /// The Studio preview: generated rows, no database.
    Mock,
}

impl ExecutionMode {
    /// The wire label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Live => "LIVE",
            Self::Mock => "MOCK",
        }
    }
}

/// Everything `executeReport` takes besides the host and the spec.
#[derive(Debug, Clone, Default)]
pub struct ExecutionOptions {
    /// The engine-injected merchant identity.
    pub merchant_scope: Option<MerchantScope>,
    /// Only set when a second MLRO/Security Admin approved the AML bypass.
    pub allow_confidential_aml_bypass: bool,
    /// Already-verified assets keyed by `asset_key`.
    pub assets: BTreeMap<String, StoredAsset>,
    /// Stored bundle id; missing comparison baselines are loaded from it.
    pub asset_bundle_id: Option<String>,
    /// The resolved header descriptor (`code@scope#vN`) for the verification hash.
    pub header_chrome: Option<String>,
    /// The resolved footer descriptor.
    pub footer_chrome: Option<String>,
    /// Server-resolved chrome variables (never user inputs).
    pub chrome_variables: TextMap,
    /// Extra image assets (chrome) to placeholder in MOCK mode.
    pub chrome_placeholder_assets: Vec<(String, String)>,
}

/// One execution request.
#[derive(Debug, Clone)]
pub struct ExecuteRequest<'a> {
    /// The verified descriptor.
    pub spec: &'a ReportSpec,
    /// The caller's inputs (defaults are resolved by the executor).
    pub inputs: &'a Map<String, Value>,
    /// The authenticated principal.
    pub actor: &'a ReportActor,
    /// Options.
    pub options: ExecutionOptions,
    /// Live or mock.
    pub mode: ExecutionMode,
}

impl<'a> ExecuteRequest<'a> {
    /// A live request with no options.
    #[must_use]
    pub fn new(
        spec: &'a ReportSpec,
        inputs: &'a Map<String, Value>,
        actor: &'a ReportActor,
    ) -> Self {
        Self {
            spec,
            inputs,
            actor,
            options: ExecutionOptions::default(),
            mode: ExecutionMode::Live,
        }
    }

    /// Sets the options.
    #[must_use]
    pub fn with_options(mut self, options: ExecutionOptions) -> Self {
        self.options = options;
        self
    }

    /// Sets the mode.
    #[must_use]
    pub fn with_mode(mut self, mode: ExecutionMode) -> Self {
        self.mode = mode;
        self
    }
}

/// A merchant-scope mismatch (the API audits it and opens a P1 case).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerchantViolation {
    /// The TS error message.
    pub message: String,
    /// The dataset.
    pub dataset_id: String,
    /// The principal's merchant.
    pub expected: String,
    /// The value the query returned, when it was a different merchant.
    pub received: Option<String>,
}

impl std::fmt::Display for MerchantViolation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MerchantViolation {}

/// The TS engine's dataset concurrency (`mapWithConcurrency(spec.datasets, 4, ...)`).
pub const DATASET_CONCURRENCY_LIMIT: usize = 4;

/// Execution failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExecutionError {
    /// `REPORT_INPUT_VALIDATION_FAILED`.
    #[error("{0}")]
    Input(#[from] InputError),
    /// A compile error (`422 REPORT_COMPILE_ERROR`).
    #[error("{0}")]
    Compile(#[from] CompileError),
    /// The transform pipeline refused the spec.
    #[error("{0}")]
    Transform(#[from] TransformError),
    /// The read-only port failed.
    #[error("{0}")]
    Database(#[from] DatabaseError),
    /// The asset store failed.
    #[error("{0}")]
    Asset(#[from] AssetError),
    /// `CONFIDENTIAL_AML_ACCESS_REQUIRED` / `REPORT_ACCESS_DENIED`.
    #[error("{message}")]
    AccessDenied {
        /// The stable code.
        code: &'static str,
        /// The TS message.
        message: String,
    },
    /// `MERCHANT_SCOPE_VIOLATION`.
    #[error("{0}")]
    MerchantScopeViolation(Box<MerchantViolation>),
}

impl ExecutionError {
    /// The stable error code the API returns.
    #[must_use]
    pub fn code(&self) -> String {
        match self {
            Self::Input(_) => "REPORT_INPUT_VALIDATION_FAILED".to_owned(),
            Self::Compile(error) => error.code().to_owned(),
            Self::Transform(_) => "REPORT_TRANSFORM_FAILED".to_owned(),
            Self::Database(error) => {
                if error.is_read_only_violation() {
                    "REPORT_READONLY_VIOLATION".to_owned()
                } else if error.is_timeout() {
                    "REPORT_QUERY_TIMEOUT".to_owned()
                } else if error.is_lock_timeout() {
                    "REPORT_LOCK_TIMEOUT".to_owned()
                } else {
                    "REPORT_QUERY_FAILED".to_owned()
                }
            }
            Self::Asset(_) => "REPORT_ASSET_READ_FAILED".to_owned(),
            Self::AccessDenied { code, .. } => (*code).to_owned(),
            Self::MerchantScopeViolation(_) => "MERCHANT_SCOPE_VIOLATION".to_owned(),
        }
    }

    /// The advisory HTTP status (the route owns the real mapping).
    #[must_use]
    pub fn http_status(&self) -> u16 {
        match self {
            Self::Input(_) => 400,
            Self::Compile(_) | Self::Transform(_) => 422,
            Self::Database(error) => {
                if error.is_timeout() || error.is_lock_timeout() {
                    408
                } else {
                    500
                }
            }
            Self::Asset(_) => 500,
            Self::AccessDenied { .. } | Self::MerchantScopeViolation(_) => 403,
        }
    }

    /// The merchant violation, when this is one.
    #[must_use]
    pub fn merchant_violation(&self) -> Option<&MerchantViolation> {
        match self {
            Self::MerchantScopeViolation(violation) => Some(violation),
            _ => None,
        }
    }
}

/// One compiled dataset ready to run.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedDataset {
    /// `dataset_id`.
    pub dataset_id: String,
    /// The read-only query (compiled SQL, binds, timeout, row cap, label).
    pub query: ReadOnlyQuery,
    /// The row cap (`min(ds.limit, host.maxRowsPerDataset)`).
    pub row_cap: u32,
    /// Every alias the query joins (base first).
    pub aliases: Vec<String>,
    /// Aliases that received the injected merchant predicate.
    pub scope_aliases: Vec<String>,
}

/// A prepared, not-yet-executed run.
#[derive(Debug, Clone)]
pub struct PreparedExecution {
    /// The spec being executed.
    pub spec: ReportSpec,
    /// The validated, shape-ordered inputs.
    pub inputs_used: Map<String, Value>,
    /// The compiled datasets, in spec order.
    pub datasets: Vec<PreparedDataset>,
    /// The merchant scope, when the run is merchant-scoped.
    pub merchant_scope: Option<MerchantScope>,
    /// The principal.
    pub actor: ReportActor,
    /// Already-verified assets.
    pub assets: BTreeMap<String, StoredAsset>,
    /// The bundle id to load comparison baselines from.
    pub asset_bundle_id: Option<String>,
    /// The resolved header descriptor.
    pub header_chrome: Option<String>,
    /// The resolved footer descriptor.
    pub footer_chrome: Option<String>,
    /// Server-resolved chrome variables.
    pub chrome_variables: TextMap,
    /// `new Date().toISOString()`.
    pub executed_at_iso: String,
    /// Execution start (for `durationMs`).
    pub started: Instant,
    /// Warnings carried into the run (truncation is added in `finish`).
    pub diagnostics: Vec<ReportDiagnostic>,
}

/// The actor block of the bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionActor {
    /// `name` (the e-mail, else the user id).
    pub name: String,
    /// `email`.
    pub email: String,
    /// `role`.
    pub role: String,
}

/// `ReportExecutionBundle` (plus the mock preview's mode).
#[derive(Debug, Clone)]
pub struct ExecutionResult {
    /// `randomUUID()` (or `mock-preview-<base36>`).
    pub execution_id: String,
    /// `new Date().toISOString()`.
    pub executed_at_iso: String,
    /// SHA-256 of the bundle inputs/datasets/chrome/clock.
    pub verification_sha256: String,
    /// The executed spec.
    pub spec: ReportSpec,
    /// Every dataset after the transforms.
    pub datasets: DatasetMap,
    /// Per-dataset truncation flag.
    pub dataset_truncated: FlagMap,
    /// `asset_key` → data URL.
    pub asset_data_urls: TextMap,
    /// The actor block.
    pub actor: ExecutionActor,
    /// `institutionName`.
    pub institution_name: String,
    /// `defaultCurrency`.
    pub currency: String,
    /// Chrome variables (`periodSummary`, merchant identity, caller values).
    pub chrome_variables: TextMap,
    /// The validated inputs.
    pub inputs_used: Map<String, Value>,
    /// Sum of the database row counts (before transforms).
    pub row_count_total: usize,
    /// Wall-clock milliseconds.
    pub duration_ms: u64,
    /// `"replica"` / `"primary-readonly-tx"` / `"mock-preview"`.
    pub served_by_node: String,
    /// `REPORT_ENGINE_VERSION`.
    pub engine_version: String,
    /// `REPORT_SPEC_VERSION`.
    pub report_spec_version: String,
    /// Live or mock.
    pub mode: ExecutionMode,
    /// Execution warnings (truncated datasets, verifier warnings the caller attached).
    pub diagnostics: Vec<ReportDiagnostic>,
}

impl ExecutionResult {
    /// The spec's sections, for the renderer.
    #[must_use]
    pub fn sections(&self) -> &[SectionSpec] {
        &self.spec.sections
    }
}

/// `hasConfidentialAmlAccess` for a spec + actor pair.
fn check_access(
    spec: &ReportSpec,
    catalog: &Catalog,
    actor: &ReportActor,
    allow_bypass: bool,
) -> Result<(), ExecutionError> {
    let inference = infer_authorities(spec, catalog);
    if inference.requires_confidential_aml_access
        && !allow_bypass
        && !has_confidential_aml_access(actor)
    {
        return Err(ExecutionError::AccessDenied {
            code: "CONFIDENTIAL_AML_ACCESS_REQUIRED",
            message:
                "This report contains confidential AML data and requires MLRO/Compliance access or an approved AML bypass."
                    .to_owned(),
        });
    }
    Ok(())
}

fn mask_pii(value: &Value, strategy: Option<&str>) -> Value {
    if value.is_null() {
        return Value::Null;
    }
    let text = js_string_of(value);
    match strategy.unwrap_or("MASK_MIDDLE") {
        "OMIT" => Value::Null,
        "HASH_PREFIX" => Value::String(
            sha256::digest_hex(text.as_bytes())
                .chars()
                .take(12)
                .collect(),
        ),
        _ => {
            if text.contains('@') {
                let mut parts = text.splitn(3, '@');
                let local = parts.next().unwrap_or("");
                let domain = parts.next().unwrap_or("");
                return Value::String(format!(
                    "{}***@{}",
                    js_slice_utf16(local, 0, Some(1)),
                    domain
                ));
            }
            if text.encode_utf16().count() <= 4 {
                return Value::String("***".to_owned());
            }
            Value::String(format!(
                "{}***{}",
                js_slice_utf16(&text, 0, Some(2)),
                js_slice_last_utf16(&text, 2)
            ))
        }
    }
}

fn can_unmask_pii(actor: &ReportActor, host: &ExecutionHost) -> bool {
    host.pii_unmask_authorities
        .iter()
        .any(|authority| actor.authorities.contains(authority))
}

fn redact_pii_row(
    dataset: &DatasetSpec,
    row: &Row,
    catalog: &Catalog,
    host: &ExecutionHost,
    actor: &ReportActor,
) -> Row {
    if can_unmask_pii(actor, host) {
        return row.clone();
    }
    let mut output = row.clone();
    for select in &dataset.select {
        // Aggregates never reveal row-level PII (A18).
        if select.aggregate.is_some() {
            continue;
        }
        let alias = select.table_alias.as_deref().unwrap_or(&dataset.from_alias);
        let model = if alias == dataset.from_alias {
            catalog.models.get(&dataset.from_model)
        } else {
            dataset
                .joins
                .iter()
                .find(|join| join.alias == alias)
                .and_then(|join| catalog.models.get(&join.target_model))
        };
        let Some(column) = model.and_then(|model| model.columns.get(&select.column)) else {
            continue;
        };
        if column.sensitivity != Sensitivity::PiiMasked {
            continue;
        }
        // `output[alias] = maskPii(...)` only when the row carries the alias (an absent alias would
        // serialise as an explicit null, which the TS bundle omits).
        if let Some(value) = row.get(&select.alias) {
            let masked = mask_pii(value, column.redaction_strategy.as_deref());
            output.insert(select.alias.clone(), masked);
        }
    }
    output
}

/// `{ ...input.chromeVariables, periodSummary, merchantTradeName, merchantLegalName,
/// merchantDisplayName }` with the TS fallbacks.
#[must_use]
pub fn build_chrome_variables(inputs_used: &Map<String, Value>, provided: &TextMap) -> TextMap {
    let mut variables = TextMap::new();
    for (key, value) in provided.iter() {
        variables.insert(key, value.clone());
    }
    let period_summary =
        inputs::first_period(inputs_used).map_or_else(String::new, |(start, end)| {
            format!(
                "{} – {}",
                js_slice_utf16(&start, 0, Some(10)),
                js_slice_utf16(&end, 0, Some(10))
            )
        });
    variables.insert("periodSummary", period_summary);
    let text_input = |key: &str| {
        inputs_used
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let trade_name = provided
        .get("merchantTradeName")
        .cloned()
        .or_else(|| text_input("merchantTradeName"))
        .unwrap_or_default();
    variables.insert("merchantTradeName", trade_name);
    let legal_name = provided
        .get("merchantLegalName")
        .cloned()
        .or_else(|| text_input("merchantLegalName"))
        .unwrap_or_default();
    variables.insert("merchantLegalName", legal_name);
    variables.insert(
        "merchantDisplayName",
        provided
            .get("merchantDisplayName")
            .cloned()
            .unwrap_or_default(),
    );
    variables
}

fn js_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

fn verification_hash(
    spec: &ReportSpec,
    inputs_used: &Map<String, Value>,
    datasets: &DatasetMap,
    header_chrome: Option<&str>,
    footer_chrome: Option<&str>,
    executed_at_iso: &str,
) -> String {
    let mut payload = Map::new();
    payload.insert(
        "reportCode".to_owned(),
        Value::String(
            spec.report
                .as_ref()
                .map_or_else(String::new, |report| report.code.clone()),
        ),
    );
    payload.insert(
        "reportVersion".to_owned(),
        Value::from(
            spec.report
                .as_ref()
                .and_then(|report| report.version)
                .unwrap_or(1),
        ),
    );
    payload.insert("inputsUsed".to_owned(), Value::Object(inputs_used.clone()));
    payload.insert("datasets".to_owned(), datasets.to_json());
    payload.insert(
        "headerChrome".to_owned(),
        header_chrome.map_or(Value::Null, |value| Value::String(value.to_owned())),
    );
    payload.insert(
        "footerChrome".to_owned(),
        footer_chrome.map_or(Value::Null, |value| Value::String(value.to_owned())),
    );
    payload.insert(
        "executedAtIso".to_owned(),
        Value::String(executed_at_iso.to_owned()),
    );
    sha256::digest_hex(js_json(&Value::Object(payload)).as_bytes())
}

pub(crate) fn base36(mut value: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_owned();
    }
    let mut digits = Vec::new();
    while value > 0 {
        let digit = usize::try_from(value % 36).unwrap_or(0);
        digits.push(char::from(*DIGITS.get(digit).unwrap_or(&b'0')));
        value /= 36;
    }
    digits.iter().rev().collect()
}

/// The executor.
pub struct ReportExecutor<'a> {
    catalog: &'a Catalog,
    host: &'a ExecutionHost,
    assets: &'a dyn AssetStore,
}

impl<'a> ReportExecutor<'a> {
    /// An executor over a catalog and a host, with no asset store.
    #[must_use]
    pub fn new(catalog: &'a Catalog, host: &'a ExecutionHost) -> Self {
        Self {
            catalog,
            host,
            assets: &NoAssets,
        }
    }

    /// An executor with an asset store (needed for bundle-backed comparison baselines).
    #[must_use]
    pub fn with_asset_store(
        catalog: &'a Catalog,
        host: &'a ExecutionHost,
        assets: &'a dyn AssetStore,
    ) -> Self {
        Self {
            catalog,
            host,
            assets,
        }
    }

    /// The host.
    #[must_use]
    pub fn host(&self) -> &ExecutionHost {
        self.host
    }

    /// The catalog.
    #[must_use]
    pub fn catalog(&self) -> &Catalog {
        self.catalog
    }

    /// The five-layer verifier (the route runs it before saving/executing; the executor itself
    /// only enforces what a run needs so it stays parity-compatible with `executeReport`).
    #[must_use]
    pub fn validate(&self, spec: &ReportSpec) -> Vec<ReportDiagnostic> {
        crate::verifier::validate_spec(
            spec,
            self.catalog,
            &crate::verifier::VerificationOptions::default(),
        )
    }

    /// Runs a request. `MOCK` never touches the database.
    pub async fn execute(
        &self,
        request: &ExecuteRequest<'_>,
        db: &dyn ReadOnlyDatabasePort,
    ) -> Result<ExecutionResult, ExecutionError> {
        if request.mode == ExecutionMode::Mock {
            return self.preview(request);
        }
        let prepared = self.prepare(request)?;
        let mut results = Vec::with_capacity(prepared.datasets.len());
        for dataset in &prepared.datasets {
            results.push(db.execute_read_only(dataset.query.clone()).await?);
        }
        self.finish(&prepared, results).await
    }

    /// The `MOCK` preview (no database, deterministic rows).
    pub fn preview(&self, request: &ExecuteRequest<'_>) -> Result<ExecutionResult, ExecutionError> {
        let now_ms = time::now_epoch_ms();
        // The Studio executes a draft before the form is filled: start from a valid sample per
        // declared input and let the caller override any of them (`synthesizeDefaultInputs`).
        let mut merged = inputs::synthesize_default_inputs(request.spec, now_ms);
        for (key, value) in request.inputs {
            merged.insert(key.clone(), value.clone());
        }
        let inputs_used = inputs::validate_inputs(request.spec, &merged, now_ms)?;
        check_access(
            request.spec,
            self.catalog,
            request.actor,
            request.options.allow_confidential_aml_bypass,
        )?;
        let actor = actor_block(request.actor);
        crate::preview::build_mock_execution(&crate::preview::MockPreviewRequest {
            spec: request.spec,
            host: self.host,
            catalog: self.catalog,
            inputs_used: &inputs_used,
            actor: &actor,
            chrome_variables: &request.options.chrome_variables,
            provided_asset_data_urls: &TextMap::new(),
            chrome_placeholder_assets: &request.options.chrome_placeholder_assets,
            now_epoch_ms: now_ms,
        })
        .map_err(ExecutionError::Transform)
    }

    /// Resolves inputs, checks access and compiles every dataset (no database access).
    pub fn prepare(
        &self,
        request: &ExecuteRequest<'_>,
    ) -> Result<PreparedExecution, ExecutionError> {
        let started = Instant::now();
        let now_ms = time::now_epoch_ms();
        let executed_at_iso = time::iso_from_epoch_ms(now_ms);
        let inputs_used = inputs::validate_inputs(request.spec, request.inputs, now_ms)?;
        check_access(
            request.spec,
            self.catalog,
            request.actor,
            request.options.allow_confidential_aml_bypass,
        )?;

        let merchant_scope = request.options.merchant_scope.clone();
        let compiler_options = CompilerOptions {
            actor_user_id: Some(request.actor.user_id.as_str()),
            now_utc_iso: Some(executed_at_iso.as_str()),
            default_currency: Some(self.host.default_currency.as_str()),
            default_currency_minor_unit_scale: self.host.default_currency_minor_unit_scale,
            max_rows_per_dataset: self.host.max_rows_per_dataset,
            merchant_scope: merchant_scope.as_ref(),
        };
        let report_code = request
            .spec
            .report
            .as_ref()
            .map_or("report", |report| report.code.as_str());

        let mut datasets = Vec::with_capacity(request.spec.datasets.len());
        for dataset in &request.spec.datasets {
            let compiled =
                compile_dataset_query(dataset, self.catalog, &inputs_used, &compiler_options)?;
            let row_cap = dataset_limit(dataset).min(self.host.max_rows_per_dataset);
            let mut aliases = vec![dataset.from_alias.clone()];
            aliases.extend(dataset.joins.iter().map(|join| join.alias.clone()));
            datasets.push(PreparedDataset {
                dataset_id: dataset.dataset_id.clone(),
                query: ReadOnlyQuery {
                    sql: compiled.sql,
                    binds: compiled.binds,
                    timeout_ms: self.host.max_query_timeout_ms,
                    max_rows: row_cap,
                    query_label: format!("report_{report_code}_{}", dataset.dataset_id),
                },
                row_cap,
                aliases,
                scope_aliases: compiled.scope_aliases,
            });
        }

        Ok(PreparedExecution {
            spec: request.spec.clone(),
            inputs_used,
            datasets,
            merchant_scope,
            actor: request.actor.clone(),
            assets: request.options.assets.clone(),
            asset_bundle_id: request.options.asset_bundle_id.clone(),
            header_chrome: request.options.header_chrome.clone(),
            footer_chrome: request.options.footer_chrome.clone(),
            chrome_variables: request.options.chrome_variables.clone(),
            executed_at_iso,
            started,
            diagnostics: Vec::new(),
        })
    }

    /// Applies scope self-validation, PII redaction, transforms and the verification hash.
    pub async fn finish(
        &self,
        prepared: &PreparedExecution,
        results: Vec<ReadOnlyResult>,
    ) -> Result<ExecutionResult, ExecutionError> {
        let spec = &prepared.spec;
        let mut datasets = DatasetMap::new();
        let mut dataset_truncated = FlagMap::new();
        let mut diagnostics = prepared.diagnostics.clone();
        let mut row_count_total = 0_usize;
        let mut served_by_node = "readonly-pool".to_owned();

        for (index, dataset) in prepared.datasets.iter().enumerate() {
            let Some(result) = results.get(index) else {
                return Err(ExecutionError::Database(DatabaseError::query(format!(
                    "missing result for dataset \"{}\"",
                    dataset.dataset_id
                ))));
            };
            let Some(spec_dataset) = spec.datasets.get(index) else {
                continue;
            };
            let mut rows = result.rows.clone();
            if let Some(scope) = prepared.merchant_scope.as_ref() {
                let injected: Vec<&str> =
                    dataset.scope_aliases.iter().map(String::as_str).collect();
                if dataset
                    .aliases
                    .iter()
                    .any(|alias| !injected.contains(&alias.as_str()))
                {
                    return Err(ExecutionError::MerchantScopeViolation(Box::new(
                        MerchantViolation {
                            message: format!(
                                "The merchant scope predicate was not injected on every alias of dataset \"{}\"",
                                dataset.dataset_id
                            ),
                            dataset_id: dataset.dataset_id.clone(),
                            expected: scope.merchant_id.clone(),
                            received: None,
                        },
                    )));
                }
                for row in &rows {
                    match row.get("__scope_merchant_id") {
                        // An aggregate over zero matching rows returns a null scope column.
                        None | Some(Value::Null) => continue,
                        Some(value) => {
                            if js_string_of(value) != scope.merchant_id {
                                return Err(ExecutionError::MerchantScopeViolation(Box::new(
                                    MerchantViolation {
                                        message: format!(
                                            "Dataset \"{}\" returned a row outside the merchant scope",
                                            dataset.dataset_id
                                        ),
                                        dataset_id: dataset.dataset_id.clone(),
                                        expected: scope.merchant_id.clone(),
                                        received: Some(js_string_of(value)),
                                    },
                                )));
                            }
                        }
                    }
                }
                rows = rows
                    .into_iter()
                    .map(|mut row| {
                        row.remove("__scope_merchant_id");
                        row
                    })
                    .collect();
            }
            let redacted: Vec<Row> = rows
                .into_iter()
                .map(|row| {
                    redact_pii_row(spec_dataset, &row, self.catalog, self.host, &prepared.actor)
                })
                .collect();
            let truncated = result.row_count >= usize::try_from(dataset.row_cap).unwrap_or(0);
            if truncated {
                diagnostics.push(
                    ReportDiagnostic::warning(
                        LAYER_EXECUTION,
                        format!("datasets.{}", dataset.dataset_id),
                        codes::DATASET_TRUNCATED,
                        format!(
                            "Dataset \"{}\" reached its row cap of {} rows; the report shows the first page only.",
                            dataset.dataset_id, dataset.row_cap
                        ),
                    )
                    .with_hint("Narrow the filters or raise the dataset limit."),
                );
            }
            datasets.insert(dataset.dataset_id.clone(), redacted);
            dataset_truncated.insert(dataset.dataset_id.clone(), truncated);
            row_count_total += result.row_count;
            served_by_node = result.served_by.clone();
        }

        let resolved_assets = assets::resolve_comparison_assets(
            spec,
            &prepared.assets,
            prepared.asset_bundle_id.as_deref(),
            self.assets,
        )
        .await?;
        let comparison_assets =
            assets::parse_comparison_assets(&resolved_assets).map_err(|error| {
                ExecutionError::Asset(AssetError {
                    message: error.to_string(),
                })
            })?;
        let final_datasets =
            execute_transform_pipeline(&datasets, &spec.transforms, &comparison_assets)?;

        let mut asset_data_urls = TextMap::new();
        for (key, url) in assets::report_asset_data_urls(
            spec,
            &prepared.assets,
            prepared.asset_bundle_id.as_deref(),
            self.assets,
        )
        .await?
        {
            asset_data_urls.insert(key, url);
        }

        let chrome_variables =
            build_chrome_variables(&prepared.inputs_used, &prepared.chrome_variables);
        let verification_sha256 = verification_hash(
            spec,
            &prepared.inputs_used,
            &final_datasets,
            prepared.header_chrome.as_deref(),
            prepared.footer_chrome.as_deref(),
            &prepared.executed_at_iso,
        );

        Ok(ExecutionResult {
            execution_id: uuid::Uuid::new_v4().to_string(),
            executed_at_iso: prepared.executed_at_iso.clone(),
            verification_sha256,
            spec: spec.clone(),
            datasets: final_datasets,
            dataset_truncated,
            asset_data_urls,
            actor: actor_block(&prepared.actor),
            institution_name: self.host.institution_name.clone(),
            currency: self.host.default_currency.clone(),
            chrome_variables,
            inputs_used: prepared.inputs_used.clone(),
            row_count_total,
            duration_ms: u64::try_from(prepared.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            served_by_node,
            engine_version: self.host.engine_version.clone(),
            report_spec_version: self.host.report_spec_version.clone(),
            mode: ExecutionMode::Live,
            diagnostics,
        })
    }
}

fn actor_block(actor: &ReportActor) -> ExecutionActor {
    ExecutionActor {
        name: actor.email.clone().unwrap_or_else(|| actor.user_id.clone()),
        email: actor.email.clone().unwrap_or_default(),
        role: actor.role.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{CatalogColumn, CatalogModel, Domain};
    use crate::diagnostics::Severity;
    use crate::runtime::{BoxFuture, ExplainPlanSummary};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn catalog() -> Catalog {
        Catalog::new()
            .with_model(
                CatalogModel::new("attempts", "payment_attempts", Domain::Payments)
                    .with_merchant_scope(crate::authority::MerchantScopable::new("merchant_id"))
                    .with_column(CatalogColumn::new("id", Sensitivity::Internal).with_type("uuid"))
                    .with_column(
                        CatalogColumn::new("merchant_id", Sensitivity::Internal).with_type("uuid"),
                    )
                    .with_column(
                        CatalogColumn::new("total", Sensitivity::Internal)
                            .with_type("bigint")
                            .with_minor_unit_scale(1_000),
                    )
                    .with_column(
                        CatalogColumn::new("email", Sensitivity::PiiMasked)
                            .with_type("string")
                            .with_redaction("MASK_MIDDLE"),
                    )
                    .with_column(
                        CatalogColumn::new("phone", Sensitivity::PiiMasked)
                            .with_type("string")
                            .with_redaction("OMIT"),
                    ),
            )
            .with_model(
                CatalogModel::new("aml_cases", "aml_cases", Domain::ComplianceAml)
                    .with_column(CatalogColumn::new("id", Sensitivity::ConfidentialAml)),
            )
    }

    fn host() -> ExecutionHost {
        ExecutionHost::new("Test Institution", "LYD")
    }

    fn spec() -> ReportSpec {
        serde_json::from_value(json!({
            "report": {"code": "merchant-settlement", "version": 3, "audience_scope": "BOTH"},
            "inputs": [
                {"key": "merchantId", "type": "entity_autocomplete", "autocomplete": {"source": "merchants"}},
                {"key": "period", "type": "daterange"}
            ],
            "datasets": [{
                "dataset_id": "totals",
                "from_model": "attempts",
                "from_alias": "pa",
                "select": [
                    {"alias": "currency", "column": "id"},
                    {"alias": "total", "column": "total", "aggregate": "SUM"},
                    {"alias": "email", "column": "email"},
                    {"alias": "phone", "column": "phone"}
                ],
                "where": {"kind": "PREDICATE", "column": "merchant_id", "op": "eq",
                    "binding": {"source": "INPUT", "input_key": "merchantId"}}
            }],
            "transforms": [],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "totals",
                "columns": [{"field": "total", "header_i18n_key": "h"}]}]
        }))
        .expect("spec")
    }

    fn actor() -> ReportActor {
        ReportActor::new("11111111-1111-4111-8111-111111111111", "FINANCE")
            .with_email("finance@example.test")
            .with_authorities(["finance:read"])
    }

    fn inputs() -> Map<String, Value> {
        json!({
            "merchantId": "11111111-1111-4111-8111-111111111111",
            "period": {"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}
        })
        .as_object()
        .cloned()
        .expect("object")
    }

    struct FakePort {
        rows: Arc<Mutex<Vec<Row>>>,
        served_by: String,
        queries: Arc<Mutex<Vec<ReadOnlyQuery>>>,
    }

    impl FakePort {
        fn new(rows: Vec<Row>) -> Self {
            Self {
                rows: Arc::new(Mutex::new(rows)),
                served_by: "primary-readonly-tx".to_owned(),
                queries: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl ReadOnlyDatabasePort for FakePort {
        fn execute_read_only<'a>(
            &'a self,
            query: ReadOnlyQuery,
        ) -> BoxFuture<'a, Result<ReadOnlyResult, DatabaseError>> {
            Box::pin(async move {
                if let Ok(mut queries) = self.queries.lock() {
                    queries.push(query);
                }
                let rows = self
                    .rows
                    .lock()
                    .map(|rows| rows.clone())
                    .unwrap_or_default();
                Ok(ReadOnlyResult {
                    row_count: rows.len(),
                    rows,
                    duration_ms: 1,
                    served_by: self.served_by.clone(),
                })
            })
        }

        fn explain_read_only<'a>(
            &'a self,
            _query: crate::runtime::ExplainQuery,
        ) -> BoxFuture<'a, Result<ExplainPlanSummary, DatabaseError>> {
            Box::pin(async { Ok(ExplainPlanSummary::default()) })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }

    fn row(value: Value) -> Row {
        value.as_object().cloned().expect("object")
    }

    #[test]
    fn execute_returns_the_bundle_with_pii_masked_and_transforms_applied() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let mut spec = spec();
        spec.transforms = serde_json::from_value(json!([{
            "operation": "COMPUTE_COLUMN",
            "target_dataset_id": "totals",
            "output_column": "total_major",
            "formula": "SAFE_DIVIDE",
            "left_operand": "total",
            "right_operand": 1000,
            "format_hint": "DECIMAL_2"
        }]))
        .expect("transforms");
        let port = FakePort::new(vec![row(json!({
            "currency": "LYD",
            "total": "5000",
            "email": "finance@example.test",
            "phone": "+218910000000"
        }))]);
        let inputs = inputs();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &inputs, &actor);
        let result = block_on(executor.execute(&request, &port)).expect("executes");
        assert_eq!(result.served_by_node, "primary-readonly-tx");
        assert_eq!(result.institution_name, "Test Institution");
        assert_eq!(result.currency, "LYD");
        assert_eq!(result.engine_version, REPORT_ENGINE_VERSION);
        assert_eq!(result.report_spec_version, REPORT_SPEC_VERSION);
        assert_eq!(result.actor.name, "finance@example.test");
        assert_eq!(result.actor.email, "finance@example.test");
        assert_eq!(result.row_count_total, 1);
        let dataset = result.datasets.rows("totals");
        assert_eq!(dataset.len(), 1);
        assert_eq!(dataset[0].get("email"), Some(&json!("f***@example.test")));
        assert_eq!(dataset[0].get("phone"), Some(&Value::Null));
        assert_eq!(dataset[0].get("total_major"), Some(&json!("5")));
        assert_eq!(result.dataset_truncated.get("totals"), Some(&false));
        assert_eq!(
            result.chrome_variables.get("periodSummary"),
            Some(&"2026-01-01 – 2026-01-31".to_owned())
        );
        assert_eq!(result.mode, ExecutionMode::Live);
        assert_eq!(result.verification_sha256.len(), 64);
        assert_eq!(result.execution_id.len(), 36);
        // The hash is stable for the same bundle (same clock and datasets).
        let payload = json!({
            "reportCode": "merchant-settlement",
            "reportVersion": 3,
            "inputsUsed": result.inputs_used,
            "datasets": result.datasets.to_json(),
            "headerChrome": null,
            "footerChrome": null,
            "executedAtIso": result.executed_at_iso,
        });
        assert_eq!(
            result.verification_sha256,
            crate::sha256::digest_hex(serde_json::to_string(&payload).expect("payload").as_bytes())
        );
        assert_eq!(
            payload["datasets"]["totals"][0]["email"],
            "f***@example.test"
        );
        // The compiled query carries the row cap and label.
        let queries = port
            .queries
            .lock()
            .map(|queries| queries.clone())
            .unwrap_or_default();
        assert_eq!(queries.len(), 1);
        assert_eq!(queries[0].query_label, "report_merchant-settlement_totals");
        assert_eq!(queries[0].max_rows, 1_000);
        assert_eq!(queries[0].timeout_ms, 15_000);
    }

    #[test]
    fn pii_unmask_authority_and_aggregate_skip_match_ts() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let mut spec = spec();
        spec.datasets[0].select = serde_json::from_value(json!([
            {"alias": "email", "column": "email"},
            {"alias": "email_count", "column": "email", "aggregate": "COUNT"}
        ]))
        .expect("select");
        let port = FakePort::new(vec![row(
            json!({"email": "finance@example.test", "email_count": 3}),
        )]);
        let security = ReportActor::new("2", "SECURITY_ADMIN").with_authorities(["security:write"]);
        let inputs = inputs();
        let request = ExecuteRequest::new(&spec, &inputs, &security);
        let result = block_on(executor.execute(&request, &port)).expect("executes");
        assert_eq!(
            result.datasets.rows("totals")[0].get("email"),
            Some(&json!("finance@example.test")),
            "security:write unmasks PII"
        );
        assert_eq!(
            result.datasets.rows("totals")[0].get("email_count"),
            Some(&json!(3))
        );
    }

    #[test]
    fn a_confidential_aml_report_requires_access_or_a_bypass() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let spec: ReportSpec = serde_json::from_value(json!({
            "report": {"code": "aml-report", "version": 1, "audience_scope": "BACKOFFICE_INTERNAL"},
            "inputs": [],
            "datasets": [{
                "dataset_id": "cases",
                "from_model": "aml_cases",
                "select": [{"alias": "id", "column": "id"}]
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "cases",
                "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        }))
        .expect("spec");
        let port = FakePort::new(Vec::new());
        let no_inputs = Map::new();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &no_inputs, &actor);
        let error = block_on(executor.execute(&request, &port)).expect_err("denied");
        assert_eq!(error.code(), "CONFIDENTIAL_AML_ACCESS_REQUIRED");
        assert_eq!(error.http_status(), 403);
        assert!(error.to_string().contains("MLRO/Compliance"));

        let mlro = ReportActor::new("3", "MLRO");
        let mlro_inputs = Map::new();
        let allowed =
            block_on(executor.execute(&ExecuteRequest::new(&spec, &mlro_inputs, &mlro), &port))
                .expect("allowed");
        assert!(allowed.datasets.rows("cases").is_empty());

        let bypass = ExecutionOptions {
            allow_confidential_aml_bypass: true,
            ..ExecutionOptions::default()
        };
        let no_inputs = Map::new();
        let request = ExecuteRequest::new(&spec, &no_inputs, &actor).with_options(bypass);
        assert!(block_on(executor.execute(&request, &port)).is_ok());
    }

    #[test]
    fn merchant_scope_rows_are_asserted_and_the_hidden_column_is_stripped() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let spec = spec();
        let options = ExecutionOptions {
            merchant_scope: Some(MerchantScope::new("11111111-1111-4111-8111-111111111111")),
            ..ExecutionOptions::default()
        };
        let port = FakePort::new(vec![row(json!({
            "currency": "LYD",
            "total": "5000",
            "email": "a@b.test",
            "phone": "1",
            "__scope_merchant_id": "11111111-1111-4111-8111-111111111111"
        }))]);
        let scoped_inputs = inputs();
        let scoped_actor = actor();
        let request =
            ExecuteRequest::new(&spec, &scoped_inputs, &scoped_actor).with_options(options);
        let result = block_on(executor.execute(&request, &port)).expect("executes");
        assert!(result.datasets.rows("totals")[0]
            .get("__scope_merchant_id")
            .is_none());

        for (scope_value, message) in [
            (
                json!("22222222-2222-4222-8222-222222222222"),
                "returned a row outside the merchant scope",
            ),
            (Value::Null, ""),
        ] {
            let options = ExecutionOptions {
                merchant_scope: Some(MerchantScope::new("11111111-1111-4111-8111-111111111111")),
                ..ExecutionOptions::default()
            };
            let port = FakePort::new(vec![row(json!({
                "currency": "LYD",
                "total": "1",
                "__scope_merchant_id": scope_value
            }))]);
            let row_inputs = inputs();
            let row_actor = actor();
            let request = ExecuteRequest::new(&spec, &row_inputs, &row_actor).with_options(options);
            let outcome = block_on(executor.execute(&request, &port));
            if message.is_empty() {
                assert!(outcome.is_ok(), "a null scope row is skipped");
            } else {
                let error = outcome.expect_err("violation");
                assert_eq!(error.code(), "MERCHANT_SCOPE_VIOLATION");
                let violation = error.merchant_violation().expect("violation");
                assert!(violation.message.contains(message));
                assert_eq!(
                    violation.received.as_deref(),
                    Some("22222222-2222-4222-8222-222222222222")
                );
            }
        }
    }

    #[test]
    fn a_dataset_at_its_row_cap_is_truncated_and_reports_a_diagnostic() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let mut spec = spec();
        if let Some(dataset) = spec.datasets.get_mut(0) {
            dataset.extra.insert("limit".to_owned(), json!(1));
        }
        let port = FakePort::new(vec![row(json!({
            "currency": "LYD", "total": "1", "email": "a@b.test", "phone": "1"
        }))]);
        let inputs = inputs();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &inputs, &actor);
        let result = block_on(executor.execute(&request, &port)).expect("executes");
        assert_eq!(result.dataset_truncated.get("totals"), Some(&true));
        assert!(result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == codes::DATASET_TRUNCATED
                && diagnostic.severity == Severity::Warning));
    }

    #[test]
    fn compile_errors_and_input_errors_map_to_the_api_codes() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let port = FakePort::new(Vec::new());
        let empty_inputs_spec = spec();
        let mut spec = spec();
        spec.datasets[0].from_model = "missing_model".to_owned();
        let inputs = inputs();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &inputs, &actor);
        let error = block_on(executor.execute(&request, &port)).expect_err("compile");
        assert_eq!(error.code(), "UNKNOWN_MODEL");
        assert_eq!(error.http_status(), 422);

        let empty_inputs = Map::new();
        let request = ExecuteRequest::new(&empty_inputs_spec, &empty_inputs, &actor);
        let error = block_on(executor.execute(&request, &port)).expect_err("input");
        assert_eq!(error.code(), "REPORT_INPUT_VALIDATION_FAILED");
        assert_eq!(error.http_status(), 400);
    }

    #[test]
    fn prepare_compiles_every_dataset_in_spec_order() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let mut spec = spec();
        let mut second = spec.datasets[0].clone();
        second.dataset_id = "second".to_owned();
        spec.datasets.push(second);
        let inputs = inputs();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &inputs, &actor);
        let prepared = executor.prepare(&request).expect("prepare");
        assert_eq!(prepared.datasets.len(), 2);
        assert_eq!(prepared.datasets[0].dataset_id, "totals");
        assert_eq!(prepared.datasets[1].dataset_id, "second");
        assert_eq!(prepared.datasets[0].aliases, vec!["pa".to_owned()]);
        assert_eq!(prepared.inputs_used.keys().collect::<Vec<_>>().len(), 2);
        assert!(prepared.merchant_scope.is_none());
    }

    #[test]
    fn mock_mode_never_touches_the_database() {
        let catalog = catalog();
        let host = host();
        let executor = ReportExecutor::new(&catalog, &host);
        let spec = spec();
        let port = FakePort::new(Vec::new());
        let inputs = inputs();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &inputs, &actor).with_mode(ExecutionMode::Mock);
        let result = block_on(executor.execute(&request, &port)).expect("mock");
        assert_eq!(result.mode, ExecutionMode::Mock);
        assert_eq!(result.served_by_node, "mock-preview");
        assert_eq!(result.duration_ms, 0);
        assert_eq!(result.verification_sha256, "mock-preview-data");
        assert!(result.execution_id.starts_with("mock-preview-"));
        assert!(!result.datasets.rows("totals").is_empty());
        assert!(
            port.queries
                .lock()
                .map(|queries| queries.is_empty())
                .unwrap_or(false),
            "no query is sent in MOCK mode"
        );
    }

    #[test]
    fn chrome_variables_follow_the_ts_fallbacks() {
        let mut inputs_used = Map::new();
        inputs_used.insert(
            "period".to_owned(),
            json!({"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}),
        );
        inputs_used.insert("merchantTradeName".to_owned(), json!("Input Trade"));
        inputs_used.insert("merchantLegalName".to_owned(), json!("Input Legal"));
        inputs_used.insert("merchantDisplayName".to_owned(), json!("Input Display"));
        let mut provided = TextMap::new();
        provided.insert("merchantTradeName", "Provided Trade".to_owned());
        provided.insert("custom", "value".to_owned());
        let variables = build_chrome_variables(&inputs_used, &provided);
        assert_eq!(variables.get("custom"), Some(&"value".to_owned()));
        assert_eq!(
            variables.get("merchantTradeName"),
            Some(&"Provided Trade".to_owned())
        );
        assert_eq!(
            variables.get("merchantLegalName"),
            Some(&"Input Legal".to_owned())
        );
        assert_eq!(
            variables.get("merchantDisplayName"),
            Some(&"".to_owned()),
            "merchantDisplayName never falls back to an input"
        );
        assert_eq!(
            variables.get("periodSummary"),
            Some(&"2026-01-01 – 2026-01-31".to_owned())
        );
        let keys: Vec<&str> = variables.keys().collect();
        assert_eq!(
            keys,
            vec![
                "merchantTradeName",
                "custom",
                "periodSummary",
                "merchantLegalName",
                "merchantDisplayName"
            ],
            "provided keys keep their order and the TS-assigned keys follow"
        );
    }

    #[test]
    fn pii_masking_matches_mask_pii() {
        assert_eq!(
            mask_pii(&json!("finance@example.test"), None),
            json!("f***@example.test")
        );
        assert_eq!(mask_pii(&json!("a@b@c"), None), json!("a***@b"));
        assert_eq!(mask_pii(&json!("1234"), None), json!("***"));
        assert_eq!(mask_pii(&json!("12345"), None), json!("12***45"));
        assert_eq!(mask_pii(&json!("12345"), Some("OMIT")), Value::Null);
        assert_eq!(
            mask_pii(&json!("12345"), Some("HASH_PREFIX")),
            json!(crate::sha256::digest_hex(b"12345")
                .chars()
                .take(12)
                .collect::<String>())
        );
        assert_eq!(mask_pii(&Value::Null, None), Value::Null);
        // JS length counts UTF-16 units: 4 units stay "***", 5 units keep two on each side.
        assert_eq!(mask_pii(&json!("😀ab"), None), json!("***"));
        assert_eq!(mask_pii(&json!("😀abc"), None), json!("😀***bc"));
    }

    #[test]
    fn base36_matches_number_to_string_36() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        assert_eq!(base36(1_767_225_600_000), "mjuohs00");
    }

    #[test]
    fn the_asset_store_is_used_for_comparison_baselines() {
        struct Store;
        impl AssetStore for Store {
            fn get_asset_buffer<'a>(
                &'a self,
                _bundle_id: &'a str,
                relative_path: &'a str,
            ) -> BoxFuture<'a, Result<Option<StoredAsset>, AssetError>> {
                Box::pin(async move {
                    if relative_path == "baseline.json" {
                        Ok(Some(StoredAsset::new(
                            "application/json",
                            br#"[{"currency":"LYD","total":"5000"}]"#.to_vec(),
                        )))
                    } else {
                        Ok(None)
                    }
                })
            }
        }
        let catalog = catalog();
        let host = host();
        let store = Store;
        let executor = ReportExecutor::with_asset_store(&catalog, &host, &store);
        let mut spec = spec();
        spec.extra.insert(
            "required_assets".to_owned(),
            json!([{
                "asset_key": "baseline",
                "file_name": "baseline.json",
                "mime_type": "application/json",
                "purpose": "COMPARISON_BASELINE_DATA"
            }]),
        );
        spec.transforms = serde_json::from_value(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "totals",
            "asset_key": "baseline",
            "output_dataset_id": "comparison",
            "match_keys": ["currency"],
            "compare_fields": [{"dataset_field": "total", "asset_field": "total", "tolerance_minor": 0}]
        }]))
        .expect("transforms");
        let port = FakePort::new(vec![row(json!({
            "currency": "LYD", "total": "5000", "email": "a@b.test", "phone": "1"
        }))]);
        let options = ExecutionOptions {
            asset_bundle_id: Some("bundle-1".to_owned()),
            ..ExecutionOptions::default()
        };
        let inputs = inputs();
        let actor = actor();
        let request = ExecuteRequest::new(&spec, &inputs, &actor).with_options(options);
        let result = block_on(executor.execute(&request, &port)).expect("executes");
        assert_eq!(
            result.datasets.rows("comparison")[0].get("_asset_matched"),
            Some(&json!(true))
        );
        assert_eq!(
            result.datasets.rows("comparison")[0].get("_has_discrepancy"),
            Some(&json!(false))
        );
        assert!(result
            .asset_data_urls
            .get("baseline")
            .is_some_and(|url| url.starts_with("data:application/json;base64,")));
    }
}
