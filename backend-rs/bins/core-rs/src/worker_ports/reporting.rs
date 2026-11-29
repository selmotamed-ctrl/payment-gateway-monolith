//! Regulatory report output generation: `reporting-payload` seal/open and the XML/XLSX renderers.
//!
//! Port of `core-back/engine/compliance/reporting/ReportGenerationService.ts` (the parts the
//! scheduled-report worker needs) and `engine/runtime/contextCipher.ts`:
//!
//! | Step | TypeScript | Rust |
//! | :--- | :--- | :--- |
//! | payload seal | `VaultContextCipher(vault, "reporting-payload")` | [`VaultReportPayloadCipher`] (`pg-workers`) |
//! | context | `buildCanonicalReportContext` | [`pg_compliance::baseline::build_context`] |
//! | XML | `XsdXmlGenerator` over the provisional common XSD | [`pg_compliance::baseline::render_xml`] |
//! | XLSX | `renderRegulatoryWorkbook` | `pg_office::render_workbook` over the baseline sheet lists |
//! | store | `ReportGenerationService.store` | [`BaselineReportOutputGenerator::store`] |
//!
//! The output is encrypted with the `reporting-xml` / `reporting-xlsx` Vault keys and written to
//! `regulatory_report_outputs` with its SHA-256, payload SHA-256 countersignature and the schema
//! binding (rule binding first, then the authority default). A `VALIDATED` output is immutable
//! unless a person asks for a regeneration through the API; the worker never regenerates one.
//!
//! The generic XSD compiler/generator (compiled AST + mapping blueprint stored with a confirmed
//! schema) and the DOCX renderer are not ported yet: a format that needs them produces a
//! `NOT_GENERATED` output with an explicit error, exactly like a schema that is not configured.
//! This is recorded in `DEVIATIONS.md` and `PARITY.md`.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use pg_compliance::baseline::{build_context, render_xml, BaselineKind};
use pg_compliance::context::{CanonicalReportContext, ReportContextReport};
use pg_compliance::xml::{parse_safe_xml, MAX_XML_BYTES};
use pg_office::{
    render_workbook, validate_workbook, XlsxCell, XlsxColumn, XlsxColumnType, XlsxRow, XlsxSheet,
};
use pg_types::generated::enums::ReportOutputFormat;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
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
/// The DOCX Vault key (reserved; the renderer is not ported).
pub const REPORTING_DOCX_KEY: &str = "reporting-docx";
/// The payload Vault key (the worker's `encode`).
pub const REPORTING_PAYLOAD_KEY: &str = "reporting-payload";

/// The schema binding of one `(rule, format)` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaBinding {
    pub id: Uuid,
    pub version: i32,
    pub status: String,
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

    fn report_context(input: &ReportGenerationInput<'_>) -> CanonicalReportContext {
        build_context(
            input.payload,
            ReportContextReport {
                id: input.report_id.to_string(),
                report_type: input.report_type.to_owned(),
                report_code: Some(input.report_code.to_owned()),
                authority: input.authority.to_owned(),
                period_start: Some(input.period_start.to_rfc3339()),
                period_end: Some(input.period_end.to_rfc3339()),
                period_key: Some(input.period_key.to_owned()),
                due_at: Some(input.due_at.to_rfc3339()),
                required_output_formats: input
                    .required_output_formats
                    .iter()
                    .map(|format| format.to_ascii_uppercase())
                    .collect(),
            },
        )
    }

    // The trait's generation callback is fixed at eight inputs; a struct would only move the same
    // values around and obscure that this is the same call shape as `ReportGenerationService`.
    #[allow(clippy::too_many_arguments)]
    async fn store(
        &self,
        input: &ReportGenerationInput<'_>,
        format: ReportOutputFormat,
        schema: Option<&SchemaBinding>,
        content: &[u8],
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
        let key = if is_xml {
            REPORTING_XML_KEY
        } else {
            REPORTING_XLSX_KEY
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

#[async_trait]
impl ReportOutputGenerator for BaselineReportOutputGenerator {
    async fn generate(&self, input: &ReportGenerationInput<'_>) -> Result<(), WorkerError> {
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
        let context = Self::report_context(input);
        for format in formats {
            let schema = self.schema_for(input, format).await?;
            if schema.is_none() {
                self.store(
                    input,
                    format,
                    None,
                    &[],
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
            }
            let schema_ref = schema.as_ref();
            match format {
                ReportOutputFormat::Xml => {
                    if kind.xml_namespace().is_none() {
                        self.store(
                            input,
                            format,
                            schema_ref,
                            &[],
                            true,
                            "NOT_GENERATED",
                            &[error_entry(
                                "renderer",
                                "The generic XSD→XML renderer is not ported for this schema",
                            )],
                        )
                        .await?;
                        continue;
                    }
                    let xml = match render_xml(kind, &context) {
                        Ok(xml) => xml,
                        Err(error) => {
                            self.store(
                                input,
                                format,
                                schema_ref,
                                &[],
                                true,
                                "NOT_GENERATED",
                                &[error_entry("renderer", &error.to_string())],
                            )
                            .await?;
                            continue;
                        }
                    };
                    let valid = parse_safe_xml(&xml, MAX_XML_BYTES).is_ok();
                    let status =
                        schema_ref.map_or("NOT_GENERATED", |schema| status_for(schema, valid));
                    let errors = if valid {
                        Vec::new()
                    } else {
                        vec![error_entry("xml", "The generated XML is not well-formed")]
                    };
                    self.store(
                        input,
                        format,
                        schema_ref,
                        xml.as_bytes(),
                        true,
                        status,
                        &errors,
                    )
                    .await?;
                }
                ReportOutputFormat::Xlsx => {
                    if !kind.has_workbook() {
                        self.store(
                            input,
                            format,
                            schema_ref,
                            &[],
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
                                    schema_ref,
                                    &[],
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
                    let status =
                        schema_ref.map_or("NOT_GENERATED", |schema| status_for(schema, valid));
                    let errors = if valid {
                        Vec::new()
                    } else {
                        vec![error_entry("xlsx", "The generated workbook is not valid")]
                    };
                    self.store(input, format, schema_ref, &bytes, false, status, &errors)
                        .await?;
                }
                ReportOutputFormat::Docx => {
                    self.store(
                        input,
                        format,
                        schema_ref,
                        &[],
                        false,
                        "NOT_GENERATED",
                        &[error_entry(
                            "renderer",
                            "The regulatory DOCX renderer is not ported",
                        )],
                    )
                    .await?;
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
    }
}
