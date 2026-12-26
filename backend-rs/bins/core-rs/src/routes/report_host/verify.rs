//! Report and chrome verification for the admin Studio (`verifyDescriptor` / `verifyChrome`).
//!
//! Port of `lib/reportEngineSdk/verifier/ReportDryRunSimulator.ts` with the staff host:
//!
//! - Layer 1: schema shape, report identity/category/audience, bilingual `en`+`ar` completeness;
//! - Layer 2: the released `optimizationRule` checks (`INDEXED_FILTER_REQUIRED` and mandatory
//!   bounded filters), every dataset compiled against the catalogue/sample inputs, and the
//!   `EXPLAIN` cost / large-table sequential-scan diagnostics;
//! - Layer 3: authority inference plus conflict warnings;
//! - Layer 4: HTML/SVG/CSS sanitizer for `HTML_TEMPLATE`/`VECTOR_DRAW` and the ZIP asset bundle
//!   (presence, magic bytes, comparison JSON/CSV);
//! - Layer 5: read-only dry-run of every dataset with sample inputs, then the real transform
//!   pipeline.
//!
//! The response is the TS `ReportVerificationReport` (`valid`, `specVersion`, `layers`,
//! `authorityInference`, `verifiedAssets`, `diagnostics`, `aiRepairPrompt`) with the same layer
//! scorecard semantics: a layer that never ran is `SKIPPED`, never `PASSED`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use pg_report_engine::diagnostics::{ReportDiagnostic, Severity, LAYER_EXECUTION, LAYER_QUERY};
use pg_report_engine::query::CompilerOptions;
use pg_report_engine::runtime::ReadOnlyQuery;
use pg_report_engine::{
    compile_dataset_query, execute_transform_pipeline, has_errors, infer_authorities,
    normalize_spec, synthesize_default_inputs, validate_inputs, validate_spec, AuthorityInference,
    ReportSpec, VerificationOptions,
};

use pg_http::ApiError;

use super::assets::{diagnostics_json, verify_extracted_assets, VerifiedAsset};
use super::{execution_host, read_only_line, staff_catalog};

const REPORT_CATEGORIES: [&str; 7] = [
    "FINANCE_LEDGER",
    "MERCHANT_SETTLEMENT",
    "RECONCILIATION",
    "COMPLIANCE_AML",
    "GATEWAY_PERFORMANCE",
    "OPERATIONS_SUPPORT",
    "SECURITY_AUDIT",
];

fn schema_error(diagnostics: &mut Vec<ReportDiagnostic>, path: &str, message: &str) {
    diagnostics.push(ReportDiagnostic::error(
        1,
        path,
        "SCHEMA_VALIDATION_ERROR",
        message.to_owned(),
    ));
}

fn kebab_code(value: &str) -> bool {
    if !(3..=64).contains(&value.len()) {
        return false;
    }
    value.split('-').all(|segment| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
    })
}

/// The zod constraints the typed [`ReportSpec`] view cannot enforce.
pub fn staff_structural_diagnostics(spec: &ReportSpec, raw: &Value) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    match raw.get("spec_kind").and_then(Value::as_str) {
        Some("REPORT_DESCRIPTOR") => {}
        Some(other) => schema_error(
            &mut diagnostics,
            "spec_kind",
            &format!("Invalid literal value: expected \"REPORT_DESCRIPTOR\", received \"{other}\""),
        ),
        None => schema_error(&mut diagnostics, "spec_kind", "Required"),
    }
    match raw.get("spec_version").and_then(Value::as_str) {
        Some(pg_report_engine::REPORT_SPEC_VERSION) => {}
        Some(other) => schema_error(
            &mut diagnostics,
            "spec_version",
            &format!(
                "Invalid literal value: expected \"{}\", received \"{other}\"",
                pg_report_engine::REPORT_SPEC_VERSION
            ),
        ),
        None => schema_error(&mut diagnostics, "spec_version", "Required"),
    }
    let Some(report) = spec.report.as_ref() else {
        schema_error(&mut diagnostics, "report", "Required");
        return diagnostics;
    };
    if !kebab_code(&report.code) {
        schema_error(
            &mut diagnostics,
            "report.code",
            "Must be kebab-case, 3-64 characters, e.g. merchant-daily-settlement-summary",
        );
    }
    match report.category.as_deref() {
        Some(category) if REPORT_CATEGORIES.contains(&category) => {}
        Some(other) => schema_error(
            &mut diagnostics,
            "report.category",
            &format!("Invalid enum value: \"{other}\""),
        ),
        None => schema_error(&mut diagnostics, "report.category", "Required"),
    }
    if !report.audience_scope.is_known() {
        schema_error(
            &mut diagnostics,
            "report.audience_scope",
            "Invalid enum value; expected BACKOFFICE_INTERNAL, MERCHANT_FACING or BOTH",
        );
    }
    if spec.datasets.is_empty() {
        schema_error(
            &mut diagnostics,
            "datasets",
            "Array must contain at least 1 element(s)",
        );
    }
    if spec.sections.is_empty() {
        schema_error(
            &mut diagnostics,
            "sections",
            "Array must contain at least 1 element(s)",
        );
    }
    for (index, dataset) in spec.datasets.iter().enumerate() {
        if dataset.select.is_empty() {
            schema_error(
                &mut diagnostics,
                &format!("datasets[{index}].select"),
                "Array must contain at least 1 element(s)",
            );
        }
    }
    diagnostics
}

/// The sanitizer the report and asset validators share (owned by the merchant route module).
fn sanitize(html: &str, scoped_css: &str, base_path: &str) -> Vec<ReportDiagnostic> {
    super::super::merchant::report_writes::validate_safe_html_and_css(html, scoped_css, base_path)
}

/// Layer 4 markup diagnostics for every HTML/SVG section.
pub fn section_markup_diagnostics(spec: &ReportSpec) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    for (index, section) in spec.sections.iter().enumerate() {
        let path = format!("sections[{index}]({})", section.section_id);
        if section.section_type == pg_report_engine::SectionType::HtmlTemplate {
            if let Some(template) = section.html_template.as_deref() {
                diagnostics.extend(sanitize(
                    template,
                    section
                        .extra
                        .get("scoped_css")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    &path,
                ));
            }
        } else if section.section_type == pg_report_engine::SectionType::VectorDraw {
            if let Some(template) = section
                .extra
                .get("custom_svg_template")
                .and_then(Value::as_str)
            {
                diagnostics.extend(sanitize(
                    template,
                    "",
                    &format!("{path}.custom_svg_template"),
                ));
            }
        }
    }
    diagnostics
}

/// Layer 4 markup diagnostics for the inline report header/footer and the global scoped CSS
/// (`SpecReferenceValidator.ts` validates those alongside the section markup).
pub fn inline_chrome_markup_diagnostics(spec: &ReportSpec) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    let Some(layout) = spec.page_layout() else {
        return diagnostics;
    };
    for (key, path) in [
        ("inline_header_spec", "page_layout.inline_header_spec"),
        ("inline_footer_spec", "page_layout.inline_footer_spec"),
    ] {
        let Some(template) = layout.get(key) else {
            continue;
        };
        let html = template
            .get("html")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let scoped_css = template
            .get("scoped_css")
            .and_then(Value::as_str)
            .unwrap_or_default();
        diagnostics.extend(sanitize(html, scoped_css, path));
    }
    if let Some(scoped_css) = layout
        .get("global_scoped_css")
        .and_then(Value::as_str)
        .filter(|css| !css.is_empty())
    {
        diagnostics.extend(sanitize("", scoped_css, "page_layout.global_scoped_css"));
    }
    diagnostics
}

/// The TS `buildLayerScorecard`.
fn layer_scorecard(
    diagnostics: &[ReportDiagnostic],
    spec_missing: bool,
    dry_run_ran: bool,
) -> Value {
    super::super::merchant::report_writes::layer_scorecard(diagnostics, spec_missing, dry_run_ran)
}

fn verified_assets_json(assets: &[VerifiedAsset]) -> Value {
    Value::Array(
        assets
            .iter()
            .map(|asset| {
                json!({
                    "assetKey": asset.asset_key,
                    "fileName": asset.file_name,
                    "mimeType": asset.mime_type,
                    "sha256": asset.sha256,
                    "bytes": asset.bytes,
                })
            })
            .collect(),
    )
}

/// Assembles the TS `ReportVerificationReport`.
pub fn verification_report(
    raw_spec_json: &str,
    spec_version: Option<&str>,
    authority_inference: Option<&AuthorityInference>,
    assets: &[VerifiedAsset],
    diagnostics: &[ReportDiagnostic],
    dry_run_ran: bool,
) -> Value {
    let spec_missing = spec_version.is_none();
    let valid = !diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    let mut report = Map::new();
    report.insert("valid".to_owned(), Value::Bool(valid));
    report.insert(
        "specVersion".to_owned(),
        spec_version.map_or(Value::Null, |version| Value::String(version.to_owned())),
    );
    report.insert(
        "layers".to_owned(),
        layer_scorecard(diagnostics, spec_missing, dry_run_ran),
    );
    report.insert(
        "authorityInference".to_owned(),
        authority_inference.map_or(Value::Null, |inference| {
            super::super::merchant::report_writes::inference_json(inference)
        }),
    );
    report.insert("verifiedAssets".to_owned(), verified_assets_json(assets));
    report.insert("diagnostics".to_owned(), diagnostics_json(diagnostics));
    if !valid {
        report.insert(
            "aiRepairPrompt".to_owned(),
            Value::String(pg_report_engine::build_report_repair_prompt(
                raw_spec_json,
                diagnostics,
            )),
        );
    }
    Value::Object(report)
}

/// Layer 2 cost/seq-scan diagnostics from one `EXPLAIN (FORMAT JSON)` summary.
pub fn explain_diagnostics(
    path: &str,
    summary: &pg_report_engine::runtime::ExplainPlanSummary,
    max_explain_cost: u64,
    max_seq_scan_cost: u64,
) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    if summary.total_cost > max_explain_cost as f64 {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                path,
                "QUERY_COST_EXCEEDED",
                format!(
                    "PostgreSQL EXPLAIN estimated cost ({:.0}) exceeds maximum allowed report query cost ({max_explain_cost}).",
                    summary.total_cost
                ),
            )
            .with_hint("Add selective indexed WHERE predicates (such as created_at range, merchant_id, or wallet_id) or query pre-aggregated shards (gl_account_shards) instead of scanning raw rows."),
        );
    }
    if summary.has_seq_scan_on_large_table {
        // A bounded range on a single partition can legitimately choose a cheap sequential scan.
        // Only reject scans whose estimated cost is above the configured cap.
        let offending: Vec<String> = if summary.seq_scans.is_empty() {
            if summary.total_cost >= max_seq_scan_cost as f64 {
                vec![format!(
                    "{} (cost {:.0})",
                    if summary.seq_scan_tables.is_empty() {
                        "large table".to_owned()
                    } else {
                        summary.seq_scan_tables.join(", ")
                    },
                    summary.total_cost
                )]
            } else {
                Vec::new()
            }
        } else {
            summary
                .seq_scans
                .iter()
                .filter(|scan| scan.large_table && scan.total_cost >= max_seq_scan_cost as f64)
                .map(|scan| format!("{} (cost {:.0})", scan.table, scan.total_cost))
                .collect()
        };
        if !offending.is_empty() {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    path,
                    "SEQUENTIAL_SCAN_DETECTED",
                    format!(
                        "EXPLAIN detected a costly sequential scan on large table(s): {} (cap {max_seq_scan_cost}).",
                        offending.join(", ")
                    ),
                )
                .with_hint("Add selective indexed WHERE predicates (created_at range, merchant_id, status, or an id) or query pre-aggregated shards instead of scanning raw rows."),
            );
        }
    }
    diagnostics
}

/// Layer 5: compile, `EXPLAIN` (Layer 2 cost) and read-only execute every dataset, then run the
/// transforms. `catalog` selects the staff or merchant model set; the limits are the host's.
pub async fn dry_run_with(
    spec: &ReportSpec,
    files: &BTreeMap<String, Vec<u8>>,
    catalog: &pg_report_engine::Catalog,
    max_explain_cost: u64,
    max_seq_scan_cost: u64,
) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    let now_ms = pg_report_engine::time::now_epoch_ms();
    let now_iso = pg_report_engine::time::iso_from_epoch_ms(now_ms);
    let sample_inputs = synthesize_default_inputs(spec, now_ms);
    let sample_inputs = match validate_inputs(spec, &sample_inputs, now_ms) {
        Ok(inputs) => inputs,
        Err(error) => {
            diagnostics.push(ReportDiagnostic::error(
                LAYER_EXECUTION,
                "inputs",
                "DRY_RUN_EXECUTION_FAILED",
                format!("Read-only dry-run failed: {}", error.message()),
            ));
            return diagnostics;
        }
    };
    let host = execution_host();
    let options = CompilerOptions {
        actor_user_id: Some(pg_report_engine::query::ZERO_UUID),
        now_utc_iso: Some(now_iso.as_str()),
        default_currency: Some(host.default_currency.as_str()),
        default_currency_minor_unit_scale: host.default_currency_minor_unit_scale,
        max_rows_per_dataset: host.max_rows_per_dataset,
        merchant_scope: None,
    };
    let mut datasets: pg_report_engine::transform::DatasetMap =
        pg_report_engine::transform::DatasetMap::new();
    let line = match read_only_line().await {
        Ok(line) => line,
        Err(error) => {
            diagnostics.push(ReportDiagnostic::error(
                LAYER_EXECUTION,
                "datasets",
                "DRY_RUN_EXECUTION_FAILED",
                format!("Read-only dry-run failed: {}", error.message),
            ));
            return diagnostics;
        }
    };
    for (index, dataset) in spec.datasets.iter().enumerate() {
        let path = format!("datasets[{index}]({})", dataset.dataset_id);
        let compiled = match compile_dataset_query(dataset, catalog, &sample_inputs, &options) {
            Ok(compiled) => compiled,
            Err(error) => {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        path,
                        "QUERY_COMPILATION_FAILED",
                        error.message().to_owned(),
                    )
                    .with_hint("Check every model, alias, column, relation and binding against the transcript."),
                );
                continue;
            }
        };
        match line
            .explain_read_only_query(pg_report_engine::runtime::ExplainQuery::new(
                compiled.sql.clone(),
                compiled.binds.clone(),
                3_000,
            ))
            .await
        {
            Ok(summary) => {
                let explain =
                    explain_diagnostics(&path, &summary, max_explain_cost, max_seq_scan_cost);
                let failed = explain.iter().any(ReportDiagnostic::is_error);
                diagnostics.extend(explain);
                if failed {
                    continue;
                }
            }
            Err(error) => {
                tracing::warn!(
                    kind = ?error.kind,
                    sqlstate = ?error.sqlstate,
                    error = %crate::security::pan::redact_text(&error.message),
                    dataset = %dataset.dataset_id,
                    "report dry-run explain failed"
                );
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        path,
                        "QUERY_COMPILATION_FAILED",
                        safe_explain_error_message(error.kind),
                    )
                    .with_hint("Check every model, alias, column, relation and binding against the transcript."),
                );
                continue;
            }
        }
        let query = ReadOnlyQuery {
            sql: compiled.sql,
            binds: compiled.binds,
            timeout_ms: host.max_query_timeout_ms.min(5_000),
            max_rows: pg_report_engine::dataset_limit(dataset).min(host.max_rows_per_dataset),
            query_label: format!("dry_run_{}", dataset.dataset_id),
        };
        match line.execute_read_only_query(query).await {
            Ok(result) => {
                datasets.insert(dataset.dataset_id.clone(), result.rows);
            }
            Err(error) => {
                tracing::warn!(
                    kind = ?error.kind,
                    sqlstate = ?error.sqlstate,
                    error = %crate::security::pan::redact_text(&error.message),
                    dataset = %dataset.dataset_id,
                    "report dry-run execution failed"
                );
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_EXECUTION,
                        "datasets",
                        "DRY_RUN_EXECUTION_FAILED",
                        safe_dry_run_error_message(error.kind),
                    )
                    .with_hint(
                        "Check the dataset WHERE bindings, relation names, column names and input defaults; the dry-run uses synthesized sample values.",
                    ),
                );
                return diagnostics;
            }
        }
    }
    // Comparison baselines parsed from the archive, exactly like the executor.
    let required = spec.required_assets();
    let assets = super::assets::assets_by_key(&required, files);
    let comparison = match pg_report_engine::assets::parse_comparison_assets(&assets) {
        Ok(comparison) => comparison,
        Err(error) => {
            diagnostics.push(ReportDiagnostic::error(
                LAYER_EXECUTION,
                "required_assets",
                "DRY_RUN_EXECUTION_FAILED",
                format!("Read-only dry-run failed: {error}"),
            ));
            return diagnostics;
        }
    };
    if let Err(error) = execute_transform_pipeline(&datasets, &spec.transforms, &comparison) {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_EXECUTION,
                "transforms",
                "DRY_RUN_EXECUTION_FAILED",
                format!("Read-only dry-run failed: {error}"),
            )
            .with_hint("Check every transform input/output alias."),
        );
    }
    diagnostics
}

fn safe_explain_error_message(kind: pg_report_engine::runtime::DatabaseErrorKind) -> &'static str {
    use pg_report_engine::runtime::DatabaseErrorKind;
    match kind {
        DatabaseErrorKind::ReadOnlyViolation => {
            "The dataset query was rejected because it is not read-only."
        }
        DatabaseErrorKind::Timeout | DatabaseErrorKind::LockTimeout => {
            "The dataset query plan check timed out."
        }
        DatabaseErrorKind::Connection => "The reporting database is temporarily unavailable.",
        DatabaseErrorKind::Query => "The dataset could not be compiled or explained.",
    }
}

fn safe_dry_run_error_message(kind: pg_report_engine::runtime::DatabaseErrorKind) -> &'static str {
    use pg_report_engine::runtime::DatabaseErrorKind;
    match kind {
        DatabaseErrorKind::ReadOnlyViolation => {
            "Read-only dry-run rejected because the query is not read-only."
        }
        DatabaseErrorKind::Timeout | DatabaseErrorKind::LockTimeout => {
            "Read-only dry-run timed out."
        }
        DatabaseErrorKind::Connection => {
            "Read-only dry-run failed because the reporting database is temporarily unavailable."
        }
        DatabaseErrorKind::Query => "Read-only dry-run failed due to a query error.",
    }
}

/// The staff dry run with the default host limits.
pub async fn dry_run(
    spec: &ReportSpec,
    files: &BTreeMap<String, Vec<u8>>,
) -> Vec<ReportDiagnostic> {
    let limits = super::host_snapshot().host.limits;
    dry_run_with(
        spec,
        files,
        staff_catalog(),
        limits.max_explain_cost,
        limits.max_seq_scan_cost,
    )
    .await
}

/// `verifyDescriptor` with the staff host. `published_chrome_codes` feeds the chrome membership
/// check of the pure verifier.
pub async fn verify_descriptor(
    raw_spec_json: &str,
    files: &BTreeMap<String, Vec<u8>>,
    published_chrome_codes: Option<&[&str]>,
    dry_run: bool,
) -> Value {
    let mut diagnostics: Vec<ReportDiagnostic> = Vec::new();
    let parsed = match serde_json::from_str::<Value>(raw_spec_json) {
        Ok(value) => value,
        Err(error) => {
            diagnostics.push(
                ReportDiagnostic::error(
                    1,
                    "<root>",
                    "INVALID_JSON_SYNTAX",
                    format!("Spec file is not valid JSON: {error}"),
                )
                .with_hint(
                    "Return valid, parseable JSON without markdown commentary outside the JSON block.",
                ),
            );
            return verification_report(raw_spec_json, None, None, &[], &diagnostics, false);
        }
    };
    let normalized = normalize_spec(parsed);
    let spec: ReportSpec = match serde_json::from_value(normalized.clone()) {
        Ok(spec) => spec,
        Err(error) => {
            diagnostics.push(ReportDiagnostic::error(
                1,
                "<root>",
                "SCHEMA_VALIDATION_ERROR",
                format!("The report spec does not match the current schema: {error}"),
            ));
            return verification_report(raw_spec_json, None, None, &[], &diagnostics, false);
        }
    };
    diagnostics.extend(staff_structural_diagnostics(&spec, &normalized));
    diagnostics.extend(super::super::merchant::report_writes::i18n_diagnostics(
        &spec,
    ));
    diagnostics.extend(validate_spec(
        &spec,
        staff_catalog(),
        &VerificationOptions {
            published_chrome_codes,
        },
    ));
    diagnostics.extend(pg_report_engine::validate_query_safety(
        &spec,
        staff_catalog(),
    ));
    diagnostics.extend(section_markup_diagnostics(&spec));
    diagnostics.extend(inline_chrome_markup_diagnostics(&spec));

    let max_single = super::max_single_asset_bytes();
    let sanitizer = |html: &str, css: &str, path: &str| sanitize(html, css, path);
    let (verified_assets, asset_diagnostics) =
        verify_extracted_assets(&spec.required_assets(), files, max_single, &sanitizer);
    diagnostics.extend(asset_diagnostics);

    let inference = infer_authorities(&spec, staff_catalog());
    for conflict in &inference.conflict_details {
        diagnostics.push(
            ReportDiagnostic::warning(
                3,
                "datasets",
                conflict.code.clone(),
                conflict.message.clone(),
            )
            .with_hint(conflict.resolution_hint.clone()),
        );
    }

    let mut dry_run_ran = false;
    if dry_run && !has_errors(&diagnostics) {
        let dry_diagnostics = dry_run_dataset(&spec, files).await;
        dry_run_ran = true;
        diagnostics.extend(dry_diagnostics);
    }
    verification_report(
        raw_spec_json,
        spec.version.as_deref(),
        Some(&inference),
        &verified_assets,
        &diagnostics,
        dry_run_ran,
    )
}

/// The dry-run entry point (kept separate so the sync report can call it).
async fn dry_run_dataset(
    spec: &ReportSpec,
    files: &BTreeMap<String, Vec<u8>>,
) -> Vec<ReportDiagnostic> {
    dry_run(spec, files).await
}

/// `verifyChrome`: schema, i18n, sanitizer and the attached archive.
pub fn verify_chrome(raw_json: &str, files: &BTreeMap<String, Vec<u8>>) -> Value {
    let parsed = match serde_json::from_str::<Value>(raw_json) {
        Ok(value) => value,
        Err(error) => {
            let diagnostics = vec![ReportDiagnostic::error(
                1,
                "<root>",
                "INVALID_JSON_SYNTAX",
                format!("Chrome spec is not valid JSON: {error}"),
            )
            .with_hint("Return valid, parseable JSON without markdown commentary.")];
            return json!({
                "valid": false,
                "spec": Value::Null,
                "verifiedAssets": [],
                "diagnostics": diagnostics_json(&diagnostics),
                "aiRepairPrompt": pg_report_engine::build_report_repair_prompt(raw_json, &diagnostics),
            });
        }
    };
    let mut document = parsed;
    let issues = pg_report_engine::normalize_chrome_spec(&mut document);
    let mut diagnostics: Vec<ReportDiagnostic> = Vec::new();
    if !issues.is_empty() {
        for issue in &issues {
            let path = issue
                .get("path")
                .and_then(Value::as_array)
                .map(|segments| {
                    segments
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(".")
                })
                .unwrap_or_default();
            diagnostics.push(ReportDiagnostic::error(
                1,
                path,
                issue
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("SCHEMA_VALIDATION_ERROR"),
                issue
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Invalid value")
                    .to_owned(),
            ));
        }
    } else {
        diagnostics.extend(pg_report_engine::chrome_verification_diagnostics(
            &document, files,
        ));
        let html = document
            .get("template")
            .and_then(|template| template.get("html"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let css = document
            .get("template")
            .and_then(|template| template.get("scoped_css"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        diagnostics.extend(sanitize(html, css, "template"));
    }
    let valid = !has_errors(&diagnostics);
    let verified_assets: Vec<VerifiedAsset> = if valid {
        verify_extracted_assets(
            &pg_report_engine::chrome::chrome_required_assets(&document),
            files,
            super::max_single_asset_bytes(),
            &|html: &str, css: &str, path: &str| sanitize(html, css, path),
        )
        .0
    } else {
        Vec::new()
    };
    let mut report = Map::new();
    report.insert("valid".to_owned(), Value::Bool(valid));
    report.insert("spec".to_owned(), document);
    report.insert(
        "verifiedAssets".to_owned(),
        verified_assets_json(&verified_assets),
    );
    report.insert("diagnostics".to_owned(), diagnostics_json(&diagnostics));
    if !valid {
        report.insert(
            "aiRepairPrompt".to_owned(),
            Value::String(pg_report_engine::build_report_repair_prompt(
                raw_json,
                &diagnostics,
            )),
        );
    }
    Value::Object(report)
}

/// The API error for a failed save (`400 REPORT_SPEC_VERIFICATION_FAILED` / chrome equivalent).
#[must_use]
pub fn verification_failed(verification: Value, chrome: bool) -> ApiError {
    ApiError::new(
        400,
        if chrome {
            "REPORT_CHROME_VERIFICATION_FAILED"
        } else {
            "REPORT_SPEC_VERIFICATION_FAILED"
        },
        if chrome {
            "The header/footer spec failed verification"
        } else {
            "The report spec failed verification"
        },
    )
    .with_details(json!({ "verification": verification }))
}

/// True when a verification report is valid.
#[must_use]
pub fn is_valid(report: &Value) -> bool {
    report.get("valid").and_then(Value::as_bool) == Some(true)
}

/// The executed-at clock the dry run stamps (test seam).
#[must_use]
pub fn dry_run_clock() -> String {
    pg_report_engine::time::iso_from_epoch_ms(pg_report_engine::time::now_epoch_ms())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_spec() -> Value {
        json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "spec_version": "1.0",
            "report": {"code": "demo-report", "version": 1, "category": "FINANCE_LEDGER", "audience_scope": "BACKOFFICE_INTERNAL"},
            "page_layout": {"header_mode": "NONE", "footer_mode": "NONE"},
            "required_assets": [],
            "inputs": [],
            "datasets": [{
                "dataset_id": "ds",
                "from_model": "journal_entries",
                "from_alias": "t0",
                "select": [{"alias": "id", "expression": "COLUMN", "column": "id"}],
                "where": {
                    "kind": "GROUP",
                    "logic": "AND",
                    "conditions": [
                        {"kind": "PREDICATE", "column": "created_at", "op": "between",
                         "binding": {"source": "LITERAL", "value": ["2026-01-01", "2026-01-10"]}}
                    ]
                },
                "limit": 10
            }],
            "sections": [{
                "section_id": "s",
                "section_type": "DATA_TABLE",
                "dataset_id": "ds",
                "columns": [{"field": "id", "alias": "id"}]
            }],
            "i18n": {"default_locale": "en", "locales": {"en": {}, "ar": {}}}
        })
    }

    #[test]
    fn a_schema_error_reports_layer_one_and_the_repair_prompt() {
        let report = block_on(verify_descriptor(
            "{\"spec_kind\":1}",
            &BTreeMap::new(),
            None,
            false,
        ));
        assert_eq!(report["valid"], false);
        assert!(report["aiRepairPrompt"].is_string());
        assert_eq!(report["layers"][1]["status"], "SKIPPED");
        assert_eq!(report["layers"][0]["status"], "FAILED");
    }

    #[test]
    fn a_broken_json_body_is_invalid_json_syntax() {
        let report = block_on(verify_descriptor("{", &BTreeMap::new(), None, false));
        assert_eq!(report["valid"], false);
        assert_eq!(report["diagnostics"][0]["code"], "INVALID_JSON_SYNTAX");
    }

    #[test]
    fn a_missing_required_asset_is_a_layer_four_error() {
        let mut spec = minimal_spec();
        spec["required_assets"] = json!([
            {"asset_key": "logo", "file_name": "logo.png", "mime_type": "image/png", "purpose": "VISUAL_IMAGE"}
        ]);
        spec["sections"][0] = json!({
            "section_id": "s",
            "section_type": "IMAGE_BANNER",
            "dataset_id": "ds",
            "asset_key": "logo"
        });
        let report = block_on(verify_descriptor(
            &spec.to_string(),
            &BTreeMap::new(),
            None,
            false,
        ));
        let codes: Vec<&str> = report["diagnostics"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("code").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert!(codes.contains(&"REQUIRED_ASSET_MISSING_FROM_ZIP"));
        assert_eq!(report["valid"], false);
    }

    #[test]
    fn a_dangerous_html_template_is_refused() {
        let mut spec = minimal_spec();
        spec["sections"] = json!([{
            "section_id": "s",
            "section_type": "HTML_TEMPLATE",
            "html_template": "<script>alert(1)</script>"
        }]);
        let report = block_on(verify_descriptor(
            &spec.to_string(),
            &BTreeMap::new(),
            None,
            false,
        ));
        let codes: Vec<&str> = report["diagnostics"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("code").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert!(codes.contains(&"UNSAFE_HTML_TAG_FORBIDDEN"));
    }

    #[test]
    fn explain_cost_and_large_table_seq_scans_are_layer_two_errors() {
        let mut summary = pg_report_engine::runtime::ExplainPlanSummary {
            total_cost: 200_000.0,
            plan_rows: 1_000_000.0,
            has_seq_scan_on_large_table: true,
            seq_scan_tables: vec!["journal_lines_2026_01".to_owned()],
            ..Default::default()
        };
        summary.seq_scans = vec![pg_report_engine::runtime::SeqScanNode {
            table: "journal_lines_2026_01".to_owned(),
            parent_table: Some("journal_lines".to_owned()),
            total_cost: 190_000.0,
            plan_rows: 1_000_000.0,
            large_table: true,
        }];
        let diagnostics = explain_diagnostics("datasets[0](daily)", &summary, 150_000, 25_000);
        let codes: Vec<&str> = diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect();
        assert_eq!(
            codes,
            vec!["QUERY_COST_EXCEEDED", "SEQUENTIAL_SCAN_DETECTED"]
        );
        assert_eq!(diagnostics[0].layer, LAYER_QUERY);
        assert!(diagnostics[1].message.contains("journal_lines_2026_01"));

        let cheap = pg_report_engine::runtime::ExplainPlanSummary {
            total_cost: 900.0,
            has_seq_scan_on_large_table: true,
            seq_scans: vec![pg_report_engine::runtime::SeqScanNode {
                table: "journal_lines_2026_01".to_owned(),
                large_table: true,
                total_cost: 900.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(explain_diagnostics("datasets[0](daily)", &cheap, 150_000, 25_000).is_empty());
    }

    #[test]
    fn chrome_verification_matches_the_route_contract() {
        let chrome = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": "1.0",
            "chrome": {"code": "cbl-header-v1", "name": "Header", "chrome_type": "HEADER"},
            "required_assets": [],
            "i18n": {"default_locale": "en", "locales": {"en": {"k": "v"}, "ar": {"k": "س"}}},
            "template": {"html": "<div></div>"}
        });
        let report = verify_chrome(&chrome.to_string(), &BTreeMap::new());
        assert_eq!(report["valid"], true);
        assert_eq!(report["spec"]["chrome"]["height_mm"], 22.0);

        let bad = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": "1.0",
            "chrome": {"code": "bad code", "name": "x", "chrome_type": "HEADER"},
            "i18n": {"locales": {"en": {}}},
            "template": {"html": "<div></div>"}
        });
        let report = verify_chrome(&bad.to_string(), &BTreeMap::new());
        assert_eq!(report["valid"], false);
        assert!(report["aiRepairPrompt"].is_string());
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
}
