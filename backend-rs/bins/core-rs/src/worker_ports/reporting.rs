//! Regulatory report output generation: `reporting-payload` seal/open and the XML/XLSX renderers.
//!
//! Port of `core-back/engine/compliance/reporting/ReportGenerationService.ts` (the parts the
//! scheduled-report worker needs) and `engine/runtime/contextCipher.ts`:
//!
//! | Step | TypeScript | Rust |
//! | :--- | :--- | :--- |
//! | payload seal | `VaultContextCipher(vault, "reporting-payload")` | [`VaultReportPayloadCipher`] (`pg-workers`) |
//! | context | `buildCanonicalReportContext` | `pg_compliance::context::build_canonical_value` (generic) / [`pg_compliance::baseline::build_context`] (baseline) |
//! | baseline XML (STR/LTR) | `baselineSchemas.ts` goAML writer | [`pg_compliance::baseline::render_xml`] |
//! | custom XML | `XsdXmlGenerator` over the stored compiled AST + blueprint | `pg_compliance::generator::generate` |
//! | XLSX | `renderRegulatoryWorkbook` | `pg_office::render_workbook` over the baseline sheet lists |
//! | DOCX | `renderRegulatoryDocx` over the stored narrative schema | `pg_office::render_regulatory_docx` |
//! | store | `ReportGenerationService.store` | [`BaselineReportOutputGenerator::store`] |
//!
//! The output is encrypted with the `reporting-xml` / `reporting-xlsx` / `reporting-docx` Vault keys
//! and written to `regulatory_report_outputs` with its SHA-256, payload SHA-256 countersignature and
//! the schema binding (rule binding first, then the authority default). A `VALIDATED` output is
//! immutable unless a person asks for a regeneration through the API; the worker never regenerates
//! one.
//!
//! A non-baseline output is generated from the schema row itself: `compiled_definition_json` and
//! `mapping_blueprint_json` for XML, `compiled_definition_json` (or `definition_text` when the
//! compiled document carries no DOCX narrative) for DOCX. Only a missing schema, a schema without a
//! usable compiled definition, or a renderer refusal stores `NOT_GENERATED`, always with an explicit
//! error entry. A generated but structurally invalid document is stored with `INVALID`, exactly like
//! the baseline path.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pg_compliance::baseline::{build_context, render_xml, BaselineKind};
use pg_compliance::context::{CanonicalReportContext, ReportContextReport};
use pg_compliance::generator::{
    generate as generate_custom_xml, validate_xml_with_blueprint, Blueprint,
};
use pg_compliance::xml::{parse_safe_xml, CompiledSchema, XmlValidation, MAX_XML_BYTES};
use pg_office::{
    render_regulatory_docx, render_workbook, validate_workbook, DocxNarrativeSchema,
    DocxNarrativeSection, DocxNarrativeTable, DocxRenderContext, XlsxCell, XlsxColumn,
    XlsxColumnType, XlsxRow, XlsxSheet,
};
use pg_types::generated::enums::ReportOutputFormat;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use tracing::warn;
use uuid::Uuid;

use pg_workers::compliance_workers::{
    ReportGenerationInput, ReportOutputGenerator, VaultReportPayloadCipher,
};
use pg_workers::runtime::WorkerError;

/// The XML Vault key (`ReportGenerationService` `xmlCipher`).
pub const REPORTING_XML_KEY: &str = "reporting-xml";
/// The XLSX Vault key (`ReportGenerationService` `xlsxCipher`).
pub const REPORTING_XLSX_KEY: &str = "reporting-xlsx";
/// The DOCX Vault key (`ReportGenerationService` `docxCipher`).
pub const REPORTING_DOCX_KEY: &str = "reporting-docx";
/// The payload Vault key (the worker's `encode`).
pub const REPORTING_PAYLOAD_KEY: &str = "reporting-payload";

/// The largest DOCX this worker stores (a bounded renderer output; a larger document is refused).
pub const MAX_DOCX_BYTES: usize = 16 * 1024 * 1024;
/// The cap on validation issues stored for one output (a truncation marker is appended after it).
pub const MAX_VALIDATION_ERRORS: usize = 200;

/// The schema binding of one `(rule, format)` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaBinding {
    pub id: Uuid,
    pub version: i32,
    pub status: String,
}

/// The row sources `buildCanonicalReportContext` loads for an attempt-level report
/// (`ReportingRuleEvaluator.evaluate` → `PrismaReportingRuleSource.generateOutputs`).
///
/// A scheduled return is payload-driven and leaves every field empty, exactly like the worker. An
/// attempt draft fills the attempt/merchant/wallet rows and the six `goaml.*` settings so the
/// baseline STR/LTR writer sees the same `transactions[]` and institution block as TypeScript.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReportContextSources {
    /// True for an attempt-level draft (`PAYMENT_ATTEMPT`), even when the attempt row is gone.
    pub subject_report: bool,
    /// `goaml.*` settings keyed by setting key.
    pub settings: Map<String, Value>,
    /// The `payment_attempts` row joined to merchant/rail/route/gateway (`loadAttempt`).
    pub attempt: Option<Value>,
    /// The `merchants` row (`loadMerchant`).
    pub merchant: Option<Value>,
    /// The settlement wallet (`loadWallet`).
    pub wallet: Option<Value>,
    /// The `aml_cases` row when the report names one (`loadAmlCase`).
    pub aml_case: Option<Value>,
}

impl ReportContextSources {
    /// True when the report is bound to a subject row rather than a payload section.
    #[must_use]
    pub fn has_subject_context(&self) -> bool {
        self.subject_report
            || self.attempt.is_some()
            || self.merchant.is_some()
            || self.wallet.is_some()
            || self.aml_case.is_some()
    }
}

/// Generates and stores the baseline outputs.
pub struct BaselineReportOutputGenerator {
    pool: PgPool,
    payload_cipher: VaultReportPayloadCipher,
    vault: pg_crypto::Vault<pg_crypto::vault::EnvironmentKeyResolver>,
}

impl BaselineReportOutputGenerator {
    /// Builds the generator from the process Vault.
    #[must_use]
    pub fn from_process_env(pool: PgPool) -> Self {
        Self {
            pool,
            payload_cipher: VaultReportPayloadCipher::new(
                pg_crypto::vault::EnvironmentKeyResolver::from_process_env(),
            ),
            vault: pg_crypto::Vault::new(
                pg_crypto::vault::EnvironmentKeyResolver::from_process_env(),
            ),
        }
    }

    /// Builds the generator from an explicit key resolver (tests).
    #[must_use]
    pub fn new(pool: PgPool, resolver: pg_crypto::vault::EnvironmentKeyResolver) -> Self {
        Self {
            pool,
            payload_cipher: VaultReportPayloadCipher::new(resolver.clone()),
            vault: pg_crypto::Vault::new(resolver),
        }
    }

    /// The payload cipher the worker uses (the same key material).
    #[must_use]
    pub fn payload_cipher(&self) -> &VaultReportPayloadCipher {
        &self.payload_cipher
    }

    /// The stored compiled documents a non-baseline renderer reads.
    ///
    /// `None` means the schema row disappeared between the binding lookup and this read (a rare
    /// race); a database failure is an error so the worker retries on its next tick.
    async fn schema_artifacts(&self, id: Uuid) -> Result<Option<SchemaArtifacts>, WorkerError> {
        let row = sqlx::query(
            "SELECT compiled_definition_json, mapping_blueprint_json, definition_text
               FROM regulatory_report_schemas
              WHERE id = $1::uuid",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("report schema artifacts: {error}")))?;
        let Some(row) = row else {
            return Ok(None);
        };
        let decode = |column: &str, error: sqlx::Error| {
            WorkerError::Failed(format!("report schema artifacts ({column}): {error}"))
        };
        let compiled: Value = row
            .try_get("compiled_definition_json")
            .map_err(|error| decode("compiled_definition_json", error))?;
        let mapping: Value = row
            .try_get("mapping_blueprint_json")
            .map_err(|error| decode("mapping_blueprint_json", error))?;
        let definition_text: Option<String> = row
            .try_get("definition_text")
            .map_err(|error| decode("definition_text", error))?;
        Ok(Some(SchemaArtifacts {
            compiled,
            mapping,
            definition_text,
        }))
    }

    async fn schema_for(
        &self,
        input: &ReportGenerationInput<'_>,
        format: ReportOutputFormat,
    ) -> Result<Option<SchemaBinding>, WorkerError> {
        let rule: Option<(Uuid, i32, String)> = sqlx::query_as(
            "SELECT s.id, s.version, s.status::text
               FROM regulatory_rule_schema_bindings b
               JOIN regulatory_report_schemas s ON s.id = b.schema_id
              WHERE b.rule_id = $1::uuid AND b.format = $2::\"ReportOutputFormat\"
              LIMIT 1",
        )
        .bind(input.rule_id)
        .bind(format.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("report schema binding: {error}")))?;
        if let Some((id, version, status)) = rule {
            return Ok(Some(SchemaBinding {
                id,
                version,
                status,
            }));
        }
        let default: Option<(Uuid, i32, String)> = sqlx::query_as(
            "SELECT s.id, s.version, s.status::text
               FROM regulatory_schema_default_bindings b
               JOIN regulatory_report_schemas s ON s.id = b.schema_id
              WHERE b.authority = $1 AND b.report_type::text = $2 AND b.report_code = $3
                AND b.format = $4::\"ReportOutputFormat\"
              LIMIT 1",
        )
        .bind(input.authority)
        .bind(input.report_type)
        .bind(input.report_code)
        .bind(format.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("report schema binding: {error}")))?;
        Ok(default.map(|(id, version, status)| SchemaBinding {
            id,
            version,
            status,
        }))
    }

    fn report_meta(
        input: &ReportGenerationInput<'_>,
        due_at: Option<DateTime<Utc>>,
    ) -> ReportContextReport {
        ReportContextReport {
            id: input.report_id.to_string(),
            report_type: input.report_type.to_owned(),
            report_code: if input.report_code.is_empty() {
                None
            } else {
                Some(input.report_code.to_owned())
            },
            authority: input.authority.to_owned(),
            period_start: Some(input.period_start.to_rfc3339()),
            period_end: Some(input.period_end.to_rfc3339()),
            period_key: Some(input.period_key.to_owned()),
            due_at: due_at.map(|value| value.to_rfc3339()),
            required_output_formats: input
                .required_output_formats
                .iter()
                .map(|format| format.to_ascii_uppercase())
                .collect(),
        }
    }

    fn report_context(
        input: &ReportGenerationInput<'_>,
        sources: &ReportContextSources,
        due_at: Option<DateTime<Utc>>,
    ) -> Result<CanonicalReportContext, WorkerError> {
        if sources.has_subject_context() {
            return serde_json::from_value(Self::report_context_value(input, sources, due_at))
                .map_err(|error| WorkerError::Failed(format!("report subject context: {error}")));
        }
        Ok(build_context(
            input.payload,
            Self::report_meta(input, due_at),
        ))
    }

    /// The full `buildCanonicalReportContext` value the generic XML/DOCX renderers read.
    ///
    /// A scheduled return is payload-driven: the worker has no attempt/merchant/wallet/AML row
    /// binding and no settings context, so the provisional institution defaults apply, exactly like
    /// the baseline writer. The section spread and the derived `aggregates.*Rows` arrays match the
    /// TypeScript object. An attempt draft supplies [`ReportContextSources`], so the baseline
    /// STR/LTR writer receives the same `transactions[]` and `institution` block as
    /// `buildCanonicalReportContext`.
    fn report_context_value(
        input: &ReportGenerationInput<'_>,
        sources: &ReportContextSources,
        due_at: Option<DateTime<Utc>>,
    ) -> Value {
        pg_compliance::context::build_canonical_value(
            &Self::report_meta(input, due_at),
            input.payload,
            &sources.settings,
            sources.attempt.as_ref(),
            sources.merchant.as_ref(),
            sources.wallet.as_ref(),
            sources.aml_case.as_ref(),
        )
    }

    // The trait's generation callback fixes the call shape; a struct would only move the same
    // values around and obscure that this is the same call shape as `ReportGenerationService`.
    #[allow(clippy::too_many_arguments)]
    async fn store(
        &self,
        input: &ReportGenerationInput<'_>,
        format: ReportOutputFormat,
        schema: Option<&SchemaBinding>,
        content: &[u8],
        key: &'static str,
        is_xml: bool,
        validation_status: &'static str,
        errors: &[Value],
    ) -> Result<(), WorkerError> {
        let payload_text = if is_xml {
            String::from_utf8(content.to_vec())
                .map_err(|_| WorkerError::Failed("report output is not UTF-8".to_owned()))?
        } else {
            pg_crypto::encode_output(content, pg_crypto::OutputEncoding::Base64)
        };
        let ciphertext = self
            .vault
            .encrypt_secret(&payload_text, key)
            .map_err(|_| WorkerError::Failed("report output could not be encrypted".to_owned()))?;
        let content_sha = pg_crypto::sha256_hex(content);
        let payload_plain = serde_json::to_string(input.payload)
            .map_err(|_| WorkerError::Failed("report payload serialisation failed".to_owned()))?;
        let payload_sha = pg_crypto::sha256_hex(payload_plain.as_bytes());
        let errors_json = if errors.is_empty() {
            None
        } else {
            Some(Value::Array(errors.to_vec()))
        };
        let now = pg_workers::db::now_utc();

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("report output store: {error}")))?;
        let current: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, validation_status::text
               FROM regulatory_report_outputs
              WHERE report_id = $1::uuid AND format = $2::\"ReportOutputFormat\"
                AND superseded_at IS NULL
              ORDER BY revision DESC LIMIT 1 FOR UPDATE",
        )
        .bind(input.report_id)
        .bind(format.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("report output store: {error}")))?;
        if let Some((id, status)) = &current {
            if status == "VALIDATED" {
                // A validated output is immutable; a person must request the regeneration.
                tx.commit().await.map_err(|error| {
                    WorkerError::Failed(format!("report output store: {error}"))
                })?;
                warn!(
                    report = %input.report_id,
                    format = format.as_str(),
                    output = %id,
                    "report output is VALIDATED and is not regenerated by the worker"
                );
                return Ok(());
            }
            sqlx::query(
                "UPDATE regulatory_report_outputs
                    SET updated_at = $2, schema_id = $3, schema_version = $4,
                        content_ciphertext = $5, storage_object_id = NULL,
                        content_sha256 = $6, payload_sha256 = $7,
                        validation_status = $8::\"ReportOutputValidationStatus\",
                        validation_errors_json = $9::jsonb, generated_at = $2
                  WHERE id = $1::uuid",
            )
            .bind(id)
            .bind(now)
            .bind(schema.map(|schema| schema.id))
            .bind(schema.map(|schema| schema.version))
            .bind(&ciphertext)
            .bind(&content_sha)
            .bind(&payload_sha)
            .bind(validation_status)
            .bind(errors_json)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("report output store: {error}")))?;
        } else {
            let revision: i32 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(revision), 0) + 1 FROM regulatory_report_outputs
                  WHERE report_id = $1::uuid AND format = $2::\"ReportOutputFormat\"",
            )
            .bind(input.report_id)
            .bind(format.as_str())
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("report output store: {error}")))?;
            sqlx::query(
                "INSERT INTO regulatory_report_outputs (
                   id, created_at, updated_at, report_id, format, revision, schema_id,
                   schema_version, content_ciphertext, storage_object_id, content_sha256,
                   payload_sha256, validation_status, validation_errors_json, generated_at
                 ) VALUES (
                   $1::uuid, $2, $2, $3::uuid, $4::\"ReportOutputFormat\", $5, $6, $7, $8, NULL,
                   $9, $10, $11::\"ReportOutputValidationStatus\", $12::jsonb, $2
                 )",
            )
            .bind(Uuid::now_v7())
            .bind(now)
            .bind(input.report_id)
            .bind(format.as_str())
            .bind(revision)
            .bind(schema.map(|schema| schema.id))
            .bind(schema.map(|schema| schema.version))
            .bind(&ciphertext)
            .bind(&content_sha)
            .bind(&payload_sha)
            .bind(validation_status)
            .bind(errors_json)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("report output store: {error}")))?;
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("report output store: {error}")))
    }
}

fn error_entry(rule: &str, message: &str) -> Value {
    json!({ "path": "/", "rule": rule, "message": message })
}

fn status_for(schema: &SchemaBinding, valid: bool) -> &'static str {
    if !valid {
        return "INVALID";
    }
    if schema.status == "CONFIRMED" {
        "VALIDATED"
    } else {
        "PROVISIONAL_SCHEMA"
    }
}

/// The stored compiled documents a non-baseline renderer reads.
#[derive(Debug, Clone)]
struct SchemaArtifacts {
    compiled: Value,
    mapping: Value,
    definition_text: Option<String>,
}

/// Why a generic renderer did not produce content (stored as `NOT_GENERATED` with one error).
#[derive(Debug, Clone, PartialEq, Eq)]
enum RenderRefusal {
    /// The schema row has no usable compiled definition for this format.
    NotCompiled(String),
    /// The renderer refused the schema or the generated content.
    Renderer(String),
}

impl RenderRefusal {
    fn error_entry(&self) -> Value {
        match self {
            Self::NotCompiled(message) => error_entry("schema", message),
            Self::Renderer(message) => error_entry("renderer", message),
        }
    }
}

/// The rendered DOCX and its validation issues.
#[derive(Debug, Clone)]
struct RenderedDocx {
    bytes: Vec<u8>,
    issues: Vec<Value>,
}

/// The Vault key of an output format (`xmlCipher`/`xlsxCipher`/`docxCipher`).
fn output_key(format: ReportOutputFormat) -> &'static str {
    match format {
        ReportOutputFormat::Xml => REPORTING_XML_KEY,
        ReportOutputFormat::Xlsx => REPORTING_XLSX_KEY,
        ReportOutputFormat::Docx => REPORTING_DOCX_KEY,
    }
}

/// Caps the stored validation issues so one malformed document cannot write an unbounded JSON row.
fn bounded_errors(mut errors: Vec<Value>) -> Vec<Value> {
    if errors.len() > MAX_VALIDATION_ERRORS {
        let omitted = errors.len() - MAX_VALIDATION_ERRORS;
        errors.truncate(MAX_VALIDATION_ERRORS);
        errors.push(error_entry(
            "validation",
            &format!("{omitted} further validation issue(s) were omitted"),
        ));
    }
    errors
}

/// The `generate-output` issue shape (`XsdXmlValidator` issues).
fn validation_errors(validation: &XmlValidation) -> Vec<Value> {
    let issues = serde_json::to_value(&validation.issues)
        .ok()
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    bounded_errors(issues)
}

/// `XsdXmlGenerator.generate` + `validateXml` over the stored compiled definition and blueprint.
fn render_custom_xml(
    artifacts: &SchemaArtifacts,
    status: &str,
    context: &Value,
) -> Result<(String, XmlValidation), RenderRefusal> {
    let compiled: CompiledSchema =
        serde_json::from_value(artifacts.compiled.clone()).map_err(|_| {
            RenderRefusal::NotCompiled(format!(
                "The {status} XML schema has no usable compiled XSD definition"
            ))
        })?;
    let blueprint = Blueprint::from_value(&artifacts.mapping);
    let xml = generate_custom_xml(&compiled, &blueprint, context).map_err(|error| {
        RenderRefusal::Renderer(format!("The custom XSD generator failed: {error}"))
    })?;
    if xml.len() > MAX_XML_BYTES {
        return Err(RenderRefusal::Renderer(format!(
            "The generated XML exceeds the {MAX_XML_BYTES}-byte limit"
        )));
    }
    let validation = validate_xml_with_blueprint(&compiled, &blueprint, &xml);
    Ok((xml, validation))
}

/// `parseDocxNarrativeSchema`'s shape message.
const DOCX_SHAPE: &str = "A DOCX schema requires schemaVersion 1, mode DOCX, a title and sections";

/// `parseDocxNarrativeSchema`: the same normalisation the admin schema route applies.
fn normalise_docx_schema(value: &Value) -> Result<DocxNarrativeSchema, String> {
    let object = value.as_object().ok_or_else(|| DOCX_SHAPE.to_owned())?;
    let valid = object.get("schemaVersion").and_then(Value::as_i64) == Some(1)
        && object.get("mode").and_then(Value::as_str) == Some("DOCX")
        && object.get("title").is_some_and(Value::is_string)
        && object.get("sections").is_some_and(Value::is_array);
    if !valid {
        return Err(DOCX_SHAPE.to_owned());
    }
    let section_message = "Every DOCX section requires key and title";
    let mut sections = Vec::new();
    for section in object
        .get("sections")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let entry = section
            .as_object()
            .ok_or_else(|| section_message.to_owned())?;
        let key = entry
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| section_message.to_owned())?;
        let title = entry
            .get("title")
            .and_then(Value::as_str)
            .ok_or_else(|| section_message.to_owned())?;
        let heading_level = match entry.get("headingLevel").and_then(Value::as_i64) {
            Some(2) => 2,
            Some(3) => 3,
            _ => 1,
        };
        sections.push(DocxNarrativeSection {
            key: key.to_owned(),
            title: title.to_owned(),
            heading_level,
            context_path: entry
                .get("contextPath")
                .and_then(Value::as_str)
                .map(str::to_owned),
            required: entry.get("required").and_then(Value::as_bool) == Some(true),
        });
    }
    let table_message = "Every DOCX table requires title, rowsPath and columns";
    let column_message = "Every DOCX table column requires key and header";
    let mut tables = Vec::new();
    if let Some(entries) = object.get("tables").and_then(Value::as_array) {
        for table in entries {
            let entry = table.as_object().ok_or_else(|| table_message.to_owned())?;
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .ok_or_else(|| table_message.to_owned())?;
            let rows_path = entry
                .get("rowsPath")
                .and_then(Value::as_str)
                .ok_or_else(|| table_message.to_owned())?;
            let columns = entry
                .get("columns")
                .and_then(Value::as_array)
                .ok_or_else(|| table_message.to_owned())?;
            let mut shaped = Vec::with_capacity(columns.len());
            for column in columns {
                let item = column
                    .as_object()
                    .ok_or_else(|| column_message.to_owned())?;
                let key = item
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| column_message.to_owned())?;
                let header = item
                    .get("header")
                    .and_then(Value::as_str)
                    .ok_or_else(|| column_message.to_owned())?;
                shaped.push(pg_office::DocxNarrativeColumn {
                    key: key.to_owned(),
                    header: header.to_owned(),
                });
            }
            tables.push(DocxNarrativeTable {
                title: title.to_owned(),
                rows_path: rows_path.to_owned(),
                columns: shaped,
            });
        }
    }
    let schema = DocxNarrativeSchema {
        schema_version: 1,
        mode: "DOCX".to_owned(),
        title: object
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        subtitle: object
            .get("subtitle")
            .and_then(Value::as_str)
            .map(str::to_owned),
        sections,
        tables,
    };
    schema.validate()?;
    Ok(schema)
}

/// A stored compiled document that carries the DOCX narrative sections.
fn is_docx_document(value: &Value) -> bool {
    value.get("sections").is_some_and(Value::is_array)
}

/// Loads the narrative schema from `compiled_definition_json`, or from `definition_text` when the
/// compiled column does not carry a narrative document.
fn docx_narrative_schema(
    artifacts: &SchemaArtifacts,
    status: &str,
) -> Result<DocxNarrativeSchema, RenderRefusal> {
    let candidate = if is_docx_document(&artifacts.compiled) {
        Some(artifacts.compiled.clone())
    } else {
        artifacts
            .definition_text
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .filter(is_docx_document)
    };
    let Some(candidate) = candidate else {
        return Err(RenderRefusal::NotCompiled(format!(
            "The {status} DOCX schema has no usable narrative definition"
        )));
    };
    normalise_docx_schema(&candidate).map_err(|message| {
        RenderRefusal::NotCompiled(format!(
            "The {status} DOCX schema has no usable narrative definition: {message}"
        ))
    })
}

/// `documentXml`'s context resolution: `contextPath` first, otherwise `narrative[key]`.
fn docx_render_context(schema: &DocxNarrativeSchema, context: &Value) -> DocxRenderContext {
    let mut render = DocxRenderContext::default();
    for section in &schema.sections {
        let value = match section.context_path.as_deref() {
            Some(path) => pg_compliance::generator::resolve_path(context, Some(path)),
            None => context
                .get("narrative")
                .and_then(|narrative| narrative.get(&section.key)),
        };
        if let Some(value) = value {
            let text = match value {
                Value::String(text) => text.clone(),
                other if !other.is_null() => other.to_string(),
                _ => String::new(),
            };
            if !text.trim().is_empty() {
                render.sections.insert(section.key.clone(), text);
            }
        }
    }
    for table in &schema.tables {
        let Some(Value::Array(rows)) =
            pg_compliance::generator::resolve_path(context, Some(&table.rows_path)).cloned()
        else {
            continue;
        };
        let rows: Vec<std::collections::BTreeMap<String, String>> = rows
            .iter()
            .map(|row| {
                table
                    .columns
                    .iter()
                    .map(|column| {
                        let value = pg_compliance::generator::resolve_path(row, Some(&column.key));
                        let text = match value {
                            Some(Value::String(text)) => text.clone(),
                            Some(other) if !other.is_null() => other.to_string(),
                            _ => String::new(),
                        };
                        (column.key.clone(), text)
                    })
                    .collect()
            })
            .collect();
        if !rows.is_empty() {
            render.tables.insert(table.rows_path.clone(), rows);
        }
    }
    render
}

/// `renderRegulatoryDocx` over the stored narrative schema and the canonical context.
fn render_docx_output(
    artifacts: &SchemaArtifacts,
    status: &str,
    context: &Value,
) -> Result<RenderedDocx, RenderRefusal> {
    let schema = docx_narrative_schema(artifacts, status)?;
    let render_context = docx_render_context(&schema, context);
    let (bytes, issues) = render_regulatory_docx(&schema, &render_context).map_err(|error| {
        RenderRefusal::Renderer(format!("The regulatory DOCX renderer failed: {error}"))
    })?;
    if bytes.len() > MAX_DOCX_BYTES {
        return Err(RenderRefusal::Renderer(format!(
            "The rendered DOCX exceeds the {MAX_DOCX_BYTES}-byte limit"
        )));
    }
    let issues = bounded_errors(
        issues
            .into_iter()
            .map(|issue| {
                json!({
                    "path": issue.path,
                    "rule": issue.rule,
                    "message": issue.message,
                })
            })
            .collect(),
    );
    Ok(RenderedDocx { bytes, issues })
}

#[async_trait]
impl ReportOutputGenerator for BaselineReportOutputGenerator {
    async fn generate(&self, input: &ReportGenerationInput<'_>) -> Result<(), WorkerError> {
        self.generate_inner(input, &ReportContextSources::default(), Some(input.due_at))
            .await
    }
}

impl BaselineReportOutputGenerator {
    /// Generates the outputs of an attempt-level draft (`ReportingRuleEvaluator` + `generateOutputs`).
    ///
    /// The canonical context is loaded from the attempt/merchant/wallet rows like
    /// `buildCanonicalReportContext`; the report's `due_at` is `NULL` for a rule-triggered draft, so
    /// the rendered `report.dueAt` is null exactly like TypeScript.
    pub async fn generate_attempt_report(
        &self,
        input: &ReportGenerationInput<'_>,
        sources: &ReportContextSources,
    ) -> Result<(), WorkerError> {
        self.generate_inner(input, sources, None).await
    }

    async fn generate_inner(
        &self,
        input: &ReportGenerationInput<'_>,
        sources: &ReportContextSources,
        due_at: Option<DateTime<Utc>>,
    ) -> Result<(), WorkerError> {
        let formats: Vec<ReportOutputFormat> = if input.required_output_formats.is_empty() {
            vec![ReportOutputFormat::Xml]
        } else {
            input
                .required_output_formats
                .iter()
                .filter_map(|format| ReportOutputFormat::from_db_str(&format.to_ascii_uppercase()))
                .collect()
        };
        let kind = BaselineKind::from_report_code(input.report_code);
        let context = Self::report_context(input, sources, due_at)?;
        // Built lazily: a baseline-only report never needs the full canonical value.
        let mut context_value: Option<Value> = None;
        for format in formats {
            let schema = self.schema_for(input, format).await?;
            let Some(schema) = schema else {
                self.store(
                    input,
                    format,
                    None,
                    &[],
                    output_key(format),
                    format == ReportOutputFormat::Xml,
                    "NOT_GENERATED",
                    &[error_entry(
                        "schema",
                        &format!(
                            "No {} schema is configured for this report",
                            format.as_str()
                        ),
                    )],
                )
                .await?;
                continue;
            };
            match format {
                ReportOutputFormat::Xml => {
                    if kind.xml_namespace().is_some() {
                        // The provisional STR/LTR goAML writer is unchanged.
                        let xml = match render_xml(kind, &context) {
                            Ok(xml) => xml,
                            Err(error) => {
                                self.store(
                                    input,
                                    format,
                                    Some(&schema),
                                    &[],
                                    REPORTING_XML_KEY,
                                    true,
                                    "NOT_GENERATED",
                                    &[error_entry("renderer", &error.to_string())],
                                )
                                .await?;
                                continue;
                            }
                        };
                        let valid = parse_safe_xml(&xml, MAX_XML_BYTES).is_ok();
                        let status = status_for(&schema, valid);
                        let errors = if valid {
                            Vec::new()
                        } else {
                            vec![error_entry("xml", "The generated XML is not well-formed")]
                        };
                        self.store(
                            input,
                            format,
                            Some(&schema),
                            xml.as_bytes(),
                            REPORTING_XML_KEY,
                            true,
                            status,
                            &errors,
                        )
                        .await?;
                        continue;
                    }
                    // A custom schema: the stored compiled AST plus its mapping blueprint.
                    let Some(artifacts) = self.schema_artifacts(schema.id).await? else {
                        self.store(
                            input,
                            format,
                            Some(&schema),
                            &[],
                            REPORTING_XML_KEY,
                            true,
                            "NOT_GENERATED",
                            &[error_entry(
                                "schema",
                                "The reporting schema no longer exists",
                            )],
                        )
                        .await?;
                        continue;
                    };
                    match render_custom_xml(
                        &artifacts,
                        &schema.status,
                        context_value.get_or_insert_with(|| {
                            Self::report_context_value(input, sources, due_at)
                        }),
                    ) {
                        Ok((xml, validation)) => {
                            let status = status_for(&schema, validation.valid);
                            let errors = validation_errors(&validation);
                            self.store(
                                input,
                                format,
                                Some(&schema),
                                xml.as_bytes(),
                                REPORTING_XML_KEY,
                                true,
                                status,
                                &errors,
                            )
                            .await?;
                        }
                        Err(refusal) => {
                            self.store(
                                input,
                                format,
                                Some(&schema),
                                &[],
                                REPORTING_XML_KEY,
                                true,
                                "NOT_GENERATED",
                                &[refusal.error_entry()],
                            )
                            .await?;
                        }
                    }
                }
                ReportOutputFormat::Xlsx => {
                    if !kind.has_workbook() {
                        self.store(
                            input,
                            format,
                            Some(&schema),
                            &[],
                            REPORTING_XLSX_KEY,
                            false,
                            "NOT_GENERATED",
                            &[error_entry(
                                "renderer",
                                "The report code has no baseline XLSX workbook",
                            )],
                        )
                        .await?;
                        continue;
                    }
                    let sheets = baseline_workbook(kind, &context);
                    let valid = validate_workbook(&sheets).is_ok();
                    let bytes = if valid {
                        match render_workbook(&sheets) {
                            Ok(bytes) => bytes,
                            Err(error) => {
                                self.store(
                                    input,
                                    format,
                                    Some(&schema),
                                    &[],
                                    REPORTING_XLSX_KEY,
                                    false,
                                    "NOT_GENERATED",
                                    &[error_entry("renderer", &error.to_string())],
                                )
                                .await?;
                                continue;
                            }
                        }
                    } else {
                        Vec::new()
                    };
                    let status = status_for(&schema, valid);
                    let errors = if valid {
                        Vec::new()
                    } else {
                        vec![error_entry("xlsx", "The generated workbook is not valid")]
                    };
                    self.store(
                        input,
                        format,
                        Some(&schema),
                        &bytes,
                        REPORTING_XLSX_KEY,
                        false,
                        status,
                        &errors,
                    )
                    .await?;
                }
                ReportOutputFormat::Docx => {
                    let Some(artifacts) = self.schema_artifacts(schema.id).await? else {
                        self.store(
                            input,
                            format,
                            Some(&schema),
                            &[],
                            REPORTING_DOCX_KEY,
                            false,
                            "NOT_GENERATED",
                            &[error_entry(
                                "schema",
                                "The reporting schema no longer exists",
                            )],
                        )
                        .await?;
                        continue;
                    };
                    match render_docx_output(
                        &artifacts,
                        &schema.status,
                        context_value.get_or_insert_with(|| {
                            Self::report_context_value(input, sources, due_at)
                        }),
                    ) {
                        Ok(rendered) => {
                            let status = status_for(&schema, rendered.issues.is_empty());
                            self.store(
                                input,
                                format,
                                Some(&schema),
                                &rendered.bytes,
                                REPORTING_DOCX_KEY,
                                false,
                                status,
                                &rendered.issues,
                            )
                            .await?;
                        }
                        Err(refusal) => {
                            self.store(
                                input,
                                format,
                                Some(&schema),
                                &[],
                                REPORTING_DOCX_KEY,
                                false,
                                "NOT_GENERATED",
                                &[refusal.error_entry()],
                            )
                            .await?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------
// Baseline workbooks (`baselineSchemas.ts`)
// ------------------------------------------------------------------------------------------------

fn as_map(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn array<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn count(value: Option<&Value>) -> i64 {
    value.and_then(Value::as_i64).unwrap_or(0)
}

fn number_cell(value: Option<&Value>) -> XlsxCell {
    match value {
        Some(Value::Number(number)) => XlsxCell::number(number.to_string()),
        Some(Value::String(text)) => XlsxCell::number(text.clone()),
        _ => XlsxCell::number("0"),
    }
}

fn text_cell(value: Option<&Value>) -> XlsxCell {
    XlsxCell::text(text(value))
}

fn summary_sheet(context: &CanonicalReportContext) -> XlsxSheet {
    let mut sheet = XlsxSheet::new(
        "Summary",
        0,
        vec![
            XlsxColumn::new("metric", "Metric", XlsxColumnType::Text),
            XlsxColumn::new("value", "Value", XlsxColumnType::Number),
        ],
    );
    sheet.rows = context
        .aggregates
        .summary_rows
        .iter()
        .map(|row| {
            XlsxRow::new()
                .with("metric", XlsxCell::text(row.metric.clone()))
                .with("value", XlsxCell::number(row.value.to_string()))
        })
        .collect();
    sheet
}

fn payments_sheet(payload: &Value) -> XlsxSheet {
    let mut sheet = XlsxSheet::new(
        "Payments by rail",
        1,
        vec![
            XlsxColumn::new("rail", "Rail", XlsxColumnType::Text).required(),
            XlsxColumn::new("currency", "Currency", XlsxColumnType::Text).required(),
            XlsxColumn::new("attempts", "Attempts", XlsxColumnType::Number),
            XlsxColumn::new("succeeded", "Succeeded", XlsxColumnType::Number),
            XlsxColumn::new("failed", "Failed", XlsxColumnType::Number),
            XlsxColumn::new("unknown", "Unknown", XlsxColumnType::Number),
            XlsxColumn::new("successRate", "Success rate", XlsxColumnType::Text),
            XlsxColumn::new("valueSucceeded", "Value succeeded", XlsxColumnType::Text),
        ],
    );
    sheet.rows = array(payload, "/paymentsByRail")
        .iter()
        .map(|row| {
            XlsxRow::new()
                .with("rail", text_cell(row.get("rail")))
                .with("currency", text_cell(row.get("currency")))
                .with("attempts", number_cell(row.get("attempts")))
                .with("succeeded", number_cell(row.get("succeeded")))
                .with("failed", number_cell(row.get("failed")))
                .with("unknown", number_cell(row.get("unknown")))
                .with("successRate", text_cell(row.get("successRate")))
                .with("valueSucceeded", text_cell(row.get("valueSucceeded")))
        })
        .collect();
    sheet
}

fn keyed_sheet(name: &str, order: u32, header: &str, section: Option<&Value>) -> XlsxSheet {
    let mut sheet = XlsxSheet::new(
        name,
        order,
        vec![
            XlsxColumn::new("key", header, XlsxColumnType::Text).required(),
            XlsxColumn::new("currency", "Currency", XlsxColumnType::Text),
            XlsxColumn::new("count", "Count", XlsxColumnType::Number),
            XlsxColumn::new("amount", "Amount", XlsxColumnType::Text),
        ],
    );
    for (raw_key, entry) in as_map(section) {
        let (raw_key, key_currency) = raw_key
            .split_once("::")
            .map_or((raw_key.as_str(), None), |(key, currency)| {
                (key, Some(currency.to_owned()))
            });
        let entry = as_map(Some(&entry));
        let currency = {
            let declared = text(entry.get("currency"));
            if declared.is_empty() {
                key_currency.unwrap_or_default()
            } else {
                declared
            }
        };
        sheet.rows.push(
            XlsxRow::new()
                .with("key", XlsxCell::text(raw_key))
                .with("currency", XlsxCell::text(currency))
                .with("count", number_cell(entry.get("count")))
                .with("amount", text_cell(entry.get("amount"))),
        );
    }
    sheet
}

fn count_only_sheet(name: &str, order: u32, header: &str, section: Option<&Value>) -> XlsxSheet {
    let mut sheet = XlsxSheet::new(
        name,
        order,
        vec![
            XlsxColumn::new("key", header, XlsxColumnType::Text).required(),
            XlsxColumn::new("count", "Count", XlsxColumnType::Number),
        ],
    );
    for (raw_key, entry) in as_map(section) {
        let (raw_key, _) = raw_key
            .split_once("::")
            .map_or((raw_key.as_str(), None), |(key, currency)| {
                (key, Some(currency.to_owned()))
            });
        sheet.rows.push(
            XlsxRow::new()
                .with("key", XlsxCell::text(raw_key))
                .with("count", number_cell(as_map(Some(&entry)).get("count"))),
        );
    }
    sheet
}

fn funds_sheet(payload: &Value) -> XlsxSheet {
    let mut sheet = XlsxSheet::new(
        "Funds position",
        6,
        vec![
            XlsxColumn::new("accountType", "Account type", XlsxColumnType::Text).required(),
            XlsxColumn::new("currency", "Currency", XlsxColumnType::Text).required(),
            XlsxColumn::new("balance", "Balance", XlsxColumnType::Text),
        ],
    );
    sheet.rows = array(payload, "/fundsPositionAtGeneration")
        .iter()
        .map(|row| {
            XlsxRow::new()
                .with("accountType", text_cell(row.get("accountType")))
                .with("currency", text_cell(row.get("currency")))
                .with("balance", text_cell(row.get("balance")))
        })
        .collect();
    sheet
}

fn ltr_sheet(context: &CanonicalReportContext) -> XlsxSheet {
    let mut sheet = XlsxSheet::new(
        "Transactions",
        0,
        vec![
            XlsxColumn::new("reference", "Reference", XlsxColumnType::Text).required(),
            XlsxColumn::new("date", "Date", XlsxColumnType::Date),
            XlsxColumn::new("amount", "Amount", XlsxColumnType::Text),
            XlsxColumn::new("currency", "Currency", XlsxColumnType::Text),
            XlsxColumn::new("railCode", "Rail", XlsxColumnType::Text),
            XlsxColumn::new("merchantId", "Merchant", XlsxColumnType::Text),
            XlsxColumn::new("status", "Status", XlsxColumnType::Text),
        ],
    );
    sheet.rows = context
        .transactions
        .iter()
        .map(|transaction| {
            let date = transaction
                .date
                .as_deref()
                .and_then(|value| value.get(..10))
                .unwrap_or_default();
            XlsxRow::new()
                .with(
                    "reference",
                    XlsxCell::text(
                        transaction
                            .reference
                            .clone()
                            .unwrap_or_else(|| transaction.id.clone()),
                    ),
                )
                .with("date", XlsxCell::date(date))
                .with("amount", XlsxCell::text(transaction.amount.clone()))
                .with(
                    "currency",
                    XlsxCell::text(transaction.currency.clone().unwrap_or_default()),
                )
                .with(
                    "railCode",
                    XlsxCell::text(transaction.rail_code.clone().unwrap_or_default()),
                )
                .with("merchantId", XlsxCell::text(String::new()))
                .with(
                    "status",
                    XlsxCell::text(transaction.status.clone().unwrap_or_default()),
                )
        })
        .collect();
    sheet
}

/// The workbook of a baseline return (the exact sheet list of `baselineSchemas.ts`).
#[must_use]
pub fn baseline_workbook(kind: BaselineKind, context: &CanonicalReportContext) -> Vec<XlsxSheet> {
    let payload = context.aggregates.extra.clone();
    let payload_value = Value::Object(payload);
    match kind {
        BaselineKind::PspM => vec![
            summary_sheet(context),
            payments_sheet(&payload_value),
            keyed_sheet("Refunds", 2, "State", payload_value.pointer("/refunds")),
            keyed_sheet(
                "Disputes opened",
                3,
                "Status",
                payload_value.pointer("/disputesOpened"),
            ),
            keyed_sheet("Cash-outs", 4, "State", payload_value.pointer("/cashouts")),
            count_only_sheet(
                "Merchants",
                5,
                "Status",
                payload_value.pointer("/merchants/byStatusAtGeneration"),
            ),
            funds_sheet(&payload_value),
        ],
        BaselineKind::AmlQ => vec![
            summary_sheet(context),
            count_only_sheet(
                "Screenings",
                1,
                "Result",
                payload_value.pointer("/screenings"),
            ),
            count_only_sheet(
                "AML cases",
                2,
                "Status",
                payload_value.pointer("/amlCasesOpenedByCurrentStatus"),
            ),
            count_only_sheet(
                "KYB",
                3,
                "KYB status",
                payload_value.pointer("/kybStatusDistributionAtGeneration"),
            ),
        ],
        BaselineKind::AmlA => vec![
            summary_sheet(context),
            count_only_sheet(
                "AML cases",
                1,
                "Status",
                payload_value.pointer("/amlCasesOpenedByCurrentStatus"),
            ),
            count_only_sheet(
                "Risk tiers",
                2,
                "Risk tier",
                payload_value.pointer("/merchantRiskTiersAtGeneration"),
            ),
            count_only_sheet(
                "KYB",
                3,
                "KYB status",
                payload_value.pointer("/kybStatusDistributionAtGeneration"),
            ),
        ],
        BaselineKind::Ltr => vec![ltr_sheet(context)],
        BaselineKind::Str | BaselineKind::Other => Vec::new(),
    }
}

/// Kept for callers that need the raw counts (tests).
#[must_use]
pub fn section_count(payload: &Value, pointer: &str) -> i64 {
    count(payload.pointer(pointer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_compliance::context::{
        Aggregates, CanonicalReportContext, ReportContextReport, SummaryRow,
    };

    fn context() -> CanonicalReportContext {
        let mut extra = Map::new();
        extra.insert(
            "paymentsByRail".to_owned(),
            json!([{ "rail": "sadad", "currency": "LYD", "attempts": 3, "succeeded": 2,
                     "failed": 1, "unknown": 0, "successRate": "66.67",
                     "valueSucceeded": "300.0000" }]),
        );
        extra.insert(
            "refunds".to_owned(),
            json!({ "PROCESSED::LYD": { "count": 1, "amount": "10.0000" } }),
        );
        extra.insert(
            "merchants".to_owned(),
            json!({ "byStatusAtGeneration": { "ACTIVE::LYD": { "count": 2 } } }),
        );
        extra.insert(
            "fundsPositionAtGeneration".to_owned(),
            json!([{ "accountType": "TREASURY", "currency": "LYD", "balance": "100.0000" }]),
        );
        extra.insert(
            "screenings".to_owned(),
            json!({ "CLEAR::LYD": { "count": 4 } }),
        );
        CanonicalReportContext {
            institution: pg_compliance::context::InstitutionContext::default(),
            report: ReportContextReport {
                id: "r-1".to_owned(),
                report_type: "PERIODIC_RETURN".to_owned(),
                report_code: Some("PSP-M".to_owned()),
                authority: "CBL".to_owned(),
                period_start: Some("2026-10-01T00:00:00Z".to_owned()),
                period_end: Some("2026-11-01T00:00:00Z".to_owned()),
                period_key: Some("2026-10".to_owned()),
                due_at: None,
                required_output_formats: vec!["XLSX".to_owned()],
            },
            merchant: None,
            wallet: None,
            transactions: Vec::new(),
            aml_case: None,
            indicators: Vec::new(),
            aggregates: Aggregates {
                summary_rows: vec![SummaryRow {
                    metric: "Attempts".to_owned(),
                    value: 3,
                }],
                extra,
                ..Aggregates::default()
            },
            narrative: Map::new(),
            pending: Vec::new(),
        }
    }

    #[test]
    fn the_psp_m_workbook_has_the_baseline_sheets() {
        let sheets = baseline_workbook(BaselineKind::PspM, &context());
        let names: Vec<&str> = sheets.iter().map(|sheet| sheet.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Summary",
                "Payments by rail",
                "Refunds",
                "Disputes opened",
                "Cash-outs",
                "Merchants",
                "Funds position"
            ]
        );
        assert_eq!(sheets[1].rows.len(), 1);
        assert_eq!(
            sheets[1].rows[0].get("rail").map(|cell| cell.text.as_str()),
            Some("sadad")
        );
        assert_eq!(
            sheets[2].rows[0]
                .get("currency")
                .map(|cell| cell.text.as_str()),
            Some("LYD")
        );
        validate_workbook(&sheets).expect("the baseline workbook validates");
    }

    #[test]
    fn the_aml_workbooks_have_their_baseline_sheets() {
        let quarterly = baseline_workbook(BaselineKind::AmlQ, &context());
        assert_eq!(
            quarterly
                .iter()
                .map(|sheet| sheet.name.as_str())
                .collect::<Vec<_>>(),
            ["Summary", "Screenings", "AML cases", "KYB"]
        );
        validate_workbook(&quarterly).expect("AML-Q validates");
        let annual = baseline_workbook(BaselineKind::AmlA, &context());
        assert_eq!(
            annual
                .iter()
                .map(|sheet| sheet.name.as_str())
                .collect::<Vec<_>>(),
            ["Summary", "AML cases", "Risk tiers", "KYB"]
        );
        validate_workbook(&annual).expect("AML-A validates");
    }

    #[test]
    fn the_str_return_has_no_workbook() {
        assert!(baseline_workbook(BaselineKind::Str, &context()).is_empty());
        assert!(baseline_workbook(BaselineKind::Other, &context()).is_empty());
    }

    #[test]
    fn the_validation_status_matches_the_schema_state() {
        let provisional = SchemaBinding {
            id: Uuid::nil(),
            version: 1,
            status: "PROVISIONAL".to_owned(),
        };
        assert_eq!(status_for(&provisional, true), "PROVISIONAL_SCHEMA");
        assert_eq!(status_for(&provisional, false), "INVALID");
        let confirmed = SchemaBinding {
            status: "CONFIRMED".to_owned(),
            ..provisional
        };
        assert_eq!(status_for(&confirmed, true), "VALIDATED");
    }

    #[test]
    fn the_reporting_keys_are_the_typescript_ones() {
        assert_eq!(REPORTING_PAYLOAD_KEY, "reporting-payload");
        assert_eq!(REPORTING_XML_KEY, "reporting-xml");
        assert_eq!(REPORTING_XLSX_KEY, "reporting-xlsx");
        assert_eq!(REPORTING_DOCX_KEY, "reporting-docx");
        assert_eq!(output_key(ReportOutputFormat::Xml), REPORTING_XML_KEY);
        assert_eq!(output_key(ReportOutputFormat::Xlsx), REPORTING_XLSX_KEY);
        assert_eq!(output_key(ReportOutputFormat::Docx), REPORTING_DOCX_KEY);
    }

    /* ------------------------------------------------ custom XML */

    fn compiled_xsd() -> Value {
        let schema = pg_compliance::xml::compile_schema(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:test" elementFormDefault="qualified">
  <xs:element name="report">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="id" type="xs:string"/>
        <xs:element name="amount" type="xs:decimal" minOccurs="0"/>
      </xs:sequence>
    </xs:complexType>
  </xs:element>
</xs:schema>"#,
        )
        .expect("the test XSD compiles");
        serde_json::to_value(schema).expect("the compiled schema serialises")
    }

    fn custom_artifacts(mapping: Value) -> SchemaArtifacts {
        SchemaArtifacts {
            compiled: compiled_xsd(),
            mapping,
            definition_text: None,
        }
    }

    #[test]
    fn the_custom_xml_path_generates_and_validates_a_confirmed_schema() {
        let artifacts = custom_artifacts(json!({
            "schemaVersion": 1,
            "fieldBindings": [
                { "xsdPath": "/report/id", "sourceKind": "CONSTANT", "constantValue": "R-1" },
                { "xsdPath": "/report/amount", "sourceKind": "CONTEXT_PATH", "contextPath": "total",
                  "transforms": [{ "op": "format_decimal", "args": [2] }] }
            ]
        }));
        let (xml, validation) =
            render_custom_xml(&artifacts, "CONFIRMED", &json!({ "total": "12.345" }))
                .expect("the custom schema renders");
        assert_eq!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<report xmlns=\"urn:test\">\n  <id>R-1</id>\n  <amount>12.34</amount>\n</report>"
        );
        assert!(validation.valid, "{:?}", validation.issues);
        let confirmed = SchemaBinding {
            id: Uuid::nil(),
            version: 1,
            status: "CONFIRMED".to_owned(),
        };
        assert_eq!(status_for(&confirmed, validation.valid), "VALIDATED");
        assert_eq!(status_for(&confirmed, false), "INVALID");
    }

    #[test]
    fn a_schema_without_a_compiled_definition_is_not_generated() {
        let artifacts = SchemaArtifacts {
            compiled: Value::Null,
            mapping: json!({}),
            definition_text: None,
        };
        let refusal = render_custom_xml(&artifacts, "PROVISIONAL", &json!({}))
            .expect_err("a missing compiled AST is refused");
        assert_eq!(
            refusal,
            RenderRefusal::NotCompiled(
                "The PROVISIONAL XML schema has no usable compiled XSD definition".to_owned()
            )
        );
        let entry = refusal.error_entry();
        assert_eq!(entry["rule"], "schema");
        assert_eq!(
            entry["message"],
            "The PROVISIONAL XML schema has no usable compiled XSD definition"
        );
    }

    #[test]
    fn an_unsupported_transform_is_a_renderer_refusal() {
        let artifacts = custom_artifacts(json!({
            "schemaVersion": 1,
            "fieldBindings": [{
                "xsdPath": "/report/id", "sourceKind": "CONTEXT_PATH", "contextPath": "id",
                "transforms": [{ "op": "explode", "args": [] }]
            }]
        }));
        let refusal = render_custom_xml(&artifacts, "CONFIRMED", &json!({ "id": "R-1" }))
            .expect_err("the transform subset is closed");
        assert!(matches!(&refusal, RenderRefusal::Renderer(_)));
        let entry = refusal.error_entry();
        assert_eq!(entry["rule"], "renderer");
        assert!(entry["message"].as_str().is_some_and(|message| {
            message.contains("Transform operation 'explode' is not supported")
        }));
    }

    /* ------------------------------------------------ DOCX */

    fn docx_artifacts() -> SchemaArtifacts {
        SchemaArtifacts {
            compiled: json!({
                "schemaVersion": 1,
                "mode": "DOCX",
                "title": "Incident report",
                "subtitle": "Provisional",
                "sections": [
                    { "key": "summary", "title": "Summary", "required": true },
                    { "key": "rootCause", "title": "Root cause", "headingLevel": 2, "required": true }
                ],
                "tables": [{
                    "title": "Transactions",
                    "rowsPath": "transactions",
                    "columns": [
                        { "key": "reference", "header": "Reference" },
                        { "key": "amount", "header": "Amount" }
                    ]
                }]
            }),
            mapping: json!({ "schemaVersion": 1 }),
            definition_text: None,
        }
    }

    #[test]
    fn the_docx_normalisation_matches_the_admin_route() {
        let schema = normalise_docx_schema(&docx_artifacts().compiled).expect("a valid narrative");
        assert_eq!(schema.mode, "DOCX");
        assert_eq!(schema.sections.len(), 2);
        assert_eq!(schema.sections[0].heading_level, 1);
        assert_eq!(schema.sections[1].heading_level, 2);
        assert!(schema.sections[0].required);
        assert_eq!(
            normalise_docx_schema(&json!({
                "schemaVersion": 1, "mode": "XLSX", "title": "x", "sections": []
            }))
            .expect_err("the wrong mode is refused"),
            DOCX_SHAPE
        );
    }

    #[test]
    fn the_docx_render_context_resolves_narrative_and_table_rows() {
        let artifacts = docx_artifacts();
        let schema =
            docx_narrative_schema(&artifacts, "PROVISIONAL").expect("the narrative parses");
        let context = json!({
            "narrative": { "summary": "A short summary", "rootCause": "" },
            "transactions": [{ "reference": "ATT-1", "amount": "10.0000" }]
        });
        let render = docx_render_context(&schema, &context);
        assert_eq!(
            render.sections.get("summary").map(String::as_str),
            Some("A short summary")
        );
        assert!(!render.sections.contains_key("rootCause"));
        assert_eq!(render.tables.get("transactions").map(Vec::len), Some(1));
        assert_eq!(
            render.tables["transactions"][0]
                .get("reference")
                .map(String::as_str),
            Some("ATT-1")
        );
    }

    #[test]
    fn the_docx_output_is_rendered_and_missing_required_sections_are_reported() {
        use std::io::Read;

        let artifacts = docx_artifacts();
        let context = json!({ "narrative": { "summary": "A <summary>" } });
        let rendered =
            render_docx_output(&artifacts, "PROVISIONAL", &context).expect("the DOCX renders");
        assert_eq!(rendered.issues.len(), 1);
        assert_eq!(rendered.issues[0]["path"], "/narrative/rootCause");
        assert_eq!(rendered.issues[0]["rule"], "REQUIRED_SECTION");
        let provisional = SchemaBinding {
            id: Uuid::nil(),
            version: 1,
            status: "PROVISIONAL".to_owned(),
        };
        assert_eq!(
            status_for(&provisional, rendered.issues.is_empty()),
            "INVALID"
        );
        assert_eq!(status_for(&provisional, true), "PROVISIONAL_SCHEMA");

        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(rendered.bytes)).expect("a DOCX zip package");
        let mut document = String::new();
        archive
            .by_name("word/document.xml")
            .expect("the document part")
            .read_to_string(&mut document)
            .expect("the document part is UTF-8");
        assert!(document.contains("Incident report"));
        assert!(document.contains("A &lt;summary&gt;"));
    }

    #[test]
    fn a_docx_schema_without_a_narrative_is_not_generated() {
        let artifacts = SchemaArtifacts {
            compiled: json!({}),
            mapping: json!({}),
            definition_text: None,
        };
        let refusal = render_docx_output(&artifacts, "DRAFT", &json!({}))
            .expect_err("there is no narrative document");
        assert_eq!(
            refusal,
            RenderRefusal::NotCompiled(
                "The DRAFT DOCX schema has no usable narrative definition".to_owned()
            )
        );
        assert_eq!(refusal.error_entry()["rule"], "schema");
    }

    #[test]
    fn the_docx_definition_text_is_the_fallback_for_the_compiled_column() {
        let mut artifacts = docx_artifacts();
        let definition = artifacts.compiled.to_string();
        artifacts.definition_text = Some(definition);
        artifacts.compiled = json!({});
        let rendered = render_docx_output(
            &artifacts,
            "PROVISIONAL",
            &json!({ "narrative": { "summary": "S", "rootCause": "R" } }),
        )
        .expect("the definition text is normalised");
        assert!(rendered.issues.is_empty());
    }

    #[test]
    fn validation_errors_are_bounded() {
        let errors = bounded_errors(
            (0..MAX_VALIDATION_ERRORS + 5)
                .map(|index| json!({ "path": format!("/{index}") }))
                .collect(),
        );
        assert_eq!(errors.len(), MAX_VALIDATION_ERRORS + 1);
        assert_eq!(
            errors.last().and_then(|entry| entry["rule"].as_str()),
            Some("validation")
        );
    }
}
