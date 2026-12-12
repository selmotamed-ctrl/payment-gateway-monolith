//! Dynamic authoring transcripts (P8-T01).
//!
//! Port of `core-back/lib/reportEngineSdk/transcript/{ReportTranscriptBuilder,ChromeTranscriptBuilder,
//! reportableModels}.ts` and `lib/reportEngineSdk/migrations/{buildMigrationPrompt,
//! reportMigrationRegistry}.ts`.
//!
//! Two released artefacts back the builders:
//!
//! - the staff transcript catalogue metadata in [`catalog`] pins the model/column/relation order and
//!   the `indexed`/`nullable`/`partitionedBy`/`optimizationRule` flags that the committed
//!   `admin_report_catalog.json` projection drops;
//! - the chrome transcript needs no catalogue (it lists the closed variable set and one example).
//!
//! Every rendered transcript is deterministic apart from `Generated:` (the request timestamp, or an
//! explicit [`ReportTranscriptOptions::generated_at`]). The unfiltered output is byte-identical to
//! the committed `admin_report_engine/transcript_admin.md` snapshot and the filtered output matches
//! the TypeScript builder for the `domains`/`models`/`brief` filters of
//! `GET /internal/admin/report-engine/transcript`.
//!
//! `brief` is accepted for wire parity and currently unused by the TypeScript builder (it is
//! documented as a future "suggested model subset" input), so it never changes the markdown.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod prompt;
pub mod render;

use std::collections::HashSet;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};

use crate::authority::{Catalog, CatalogModel, Domain, Sensitivity};
use crate::host::parse_domain;
use crate::host::ReportHost;
use crate::version::{
    REPORT_CHROME_TRANSCRIPT_VERSION, REPORT_ENGINE_VERSION, REPORT_SPEC_VERSION,
    REPORT_TRANSCRIPT_VERSION,
};

pub use catalog::{
    merchant_snapshot, MandatoryFilter, TranscriptCatalog, TranscriptCatalogError,
    TranscriptColumn, TranscriptModel,
};
pub use prompt::{
    build_chrome_migration_prompt, build_report_migration_prompt, find_migration_guide,
    MigrationCompatibility, MigrationIssue, MigrationPromptInput, MigrationSubject,
    ReportEngineMigrationGuide, REPORT_ENGINE_MIGRATION_GUIDES,
};
use render::{
    contract, descriptor_example, pretty_json, reference_sections, render_model_section,
    self_validation, top_ten_example, Limits, MODEL_SECTION_INTRO_MERCHANT,
    MODEL_SECTION_INTRO_STAFF, REPORT_INPUT_TYPES,
};

/// `AUTOCOMPLETE_SOURCE_KEYS`, re-exported for callers that build their own prompt text.
pub use render::{AUTOCOMPLETE_SOURCE_KEYS, MERCHANT_REPORT_AUTOCOMPLETE_SOURCE_KEYS};

/// The domains `GET /report-engine/transcript` accepts in `?domains=`.
pub const TRANSCRIPT_ALLOWED_DOMAINS: [&str; 8] = [
    "LEDGER",
    "PAYMENTS",
    "MERCHANTS",
    "COMPLIANCE_AML",
    "GATEWAYS",
    "RECONCILIATION",
    "SECURITY_AUDIT",
    "OPERATIONS",
];

/// The maximum `brief` length the route keeps (`String(brief).slice(0, 2000)`).
pub const TRANSCRIPT_BRIEF_MAX_UNITS: usize = 2000;

/// One built transcript (`ReportTranscriptResult` / `ChromeTranscriptResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptResult {
    /// `report-engine-ai-transcript-v1.1.md` or `chrome-engine-ai-transcript-v1.1.md`.
    pub filename: String,
    /// `text/markdown`.
    pub content_type: &'static str,
    /// The released markdown body.
    pub markdown: String,
    /// `REPORT_SPEC_VERSION` (report) or `REPORT_CHROME_SPEC_VERSION` (chrome).
    pub spec_version: &'static str,
    /// `REPORT_ENGINE_VERSION`.
    pub engine_version: &'static str,
    /// `REPORT_TRANSCRIPT_VERSION` / `REPORT_CHROME_TRANSCRIPT_VERSION`.
    pub transcript_version: &'static str,
}

impl TranscriptResult {
    /// The `response.json(...)` body in the TS field order.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "filename": self.filename,
            "contentType": self.content_type,
            "markdown": self.markdown,
            "specVersion": self.spec_version,
            "engineVersion": self.engine_version,
            "transcriptVersion": self.transcript_version,
        })
    }
}

/// `ReportTranscriptOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportTranscriptOptions {
    /// `domains`: only these catalogue domains (empty means all).
    pub domains: Vec<Domain>,
    /// `modelNames`: only these table names (empty means all).
    pub model_names: Vec<String>,
    /// `brief`: accepted for wire parity, unused by the released builder.
    pub brief: Option<String>,
    /// Merchant line: merchant identity rules, no staff authority list.
    pub merchant_mode: bool,
    /// `merchantAssetsEnabled` (default true); only affects the merchant asset paragraph.
    pub merchant_assets_enabled: bool,
    /// `generatedAt` (default: now, stamped with millisecond precision).
    pub generated_at: Option<DateTime<Utc>>,
}

impl Default for ReportTranscriptOptions {
    fn default() -> Self {
        Self {
            domains: Vec::new(),
            model_names: Vec::new(),
            brief: None,
            merchant_mode: false,
            merchant_assets_enabled: true,
            generated_at: None,
        }
    }
}

/// `ChromeTranscriptOptions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChromeTranscriptOptions {
    /// `generatedAt` (default: now).
    pub generated_at: Option<DateTime<Utc>>,
    /// Merchant-owned branding workflow.
    pub merchant_mode: bool,
}

/// `buildReportAuthoringTranscript`.
///
/// `catalog` is the host catalogue (models, enums, relations); `transcript_catalog` pins the
/// released order and flags ([`TranscriptCatalog::released`] for the staff line).
#[must_use]
pub fn build_report_authoring_transcript(
    host: &ReportHost,
    catalog: &Catalog,
    transcript_catalog: &TranscriptCatalog,
    options: &ReportTranscriptOptions,
) -> TranscriptResult {
    let generated_at_iso = iso_millis(options.generated_at.unwrap_or_else(Utc::now));
    let merchant_mode = options.merchant_mode;
    let merchant_assets_enabled = options.merchant_assets_enabled;

    let selected = selected_models(catalog, transcript_catalog, options);

    let mut model_sections: Vec<String> = Vec::new();
    let mut domain_order: Vec<Domain> = Vec::new();
    let mut domain_models: Vec<Vec<&CatalogModel>> = Vec::new();
    for (model, meta) in &selected {
        let fallback;
        let meta = match meta {
            Some(meta) => *meta,
            None => {
                fallback = fallback_metadata(model);
                &fallback
            }
        };
        model_sections.push(render_model_section(
            model,
            meta,
            &catalog.enums,
            merchant_mode,
        ));
        match domain_order
            .iter()
            .position(|domain| *domain == model.domain)
        {
            Some(position) => domain_models[position].push(model),
            None => {
                domain_order.push(model.domain);
                domain_models.push(vec![model]);
            }
        }
    }
    let model_sections = model_sections.join("\n\n");
    let domain_index = domain_order
        .iter()
        .zip(domain_models.iter())
        .map(|(domain, models)| {
            format!(
                "- `{}`: {}",
                domain.as_str(),
                models
                    .iter()
                    .map(|model| format!("`{}`", model.table_name))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let title = if merchant_mode {
        format!(
            "# {} — Merchant Report Authoring Transcript (v{REPORT_TRANSCRIPT_VERSION})",
            host.institution_name
        )
    } else {
        format!(
            "# {} — Dynamic Report Engine AI Authoring Transcript (v{REPORT_TRANSCRIPT_VERSION})",
            host.institution_name
        )
    };

    let mut lines: Vec<String> = vec![
        title,
        format!(
            "Generated: `{generated_at_iso}` | Default Currency: `{}` | Default Timezone: `{}` | Spec version: `{REPORT_SPEC_VERSION}`",
            host.default_currency, host.default_timezone
        ),
        String::new(),
    ];
    lines.extend(self_validation(merchant_mode));
    lines.extend(contract(merchant_mode));
    lines.push("## 3. Reportable Models, Columns and Query Rules".to_owned());
    lines.push(if merchant_mode {
        MODEL_SECTION_INTRO_MERCHANT.to_owned()
    } else {
        MODEL_SECTION_INTRO_STAFF.to_owned()
    });
    lines.push(String::new());
    lines.push("### 3.1 Model index".to_owned());
    lines.push(domain_index);
    lines.push(String::new());
    lines.push("### 3.2 Model catalog".to_owned());
    lines.push(model_sections);
    lines.push(String::new());
    lines.extend(reference_sections(merchant_mode, merchant_assets_enabled));
    lines.push("## 10. Complete Bilingual Example".to_owned());
    lines.push("```json".to_owned());
    lines.push(pretty_json(&descriptor_example(merchant_mode)));
    lines.push("```".to_owned());
    lines.push(String::new());
    lines.push("## 11. Minimal Top-10 Example (back-office)".to_owned());
    lines.push("```json".to_owned());
    lines.push(pretty_json(&top_ten_example()));
    lines.push("```".to_owned());

    TranscriptResult {
        filename: format!("report-engine-ai-transcript-v{REPORT_TRANSCRIPT_VERSION}.md"),
        content_type: "text/markdown",
        markdown: lines.join("\n"),
        spec_version: REPORT_SPEC_VERSION,
        engine_version: REPORT_ENGINE_VERSION,
        transcript_version: REPORT_TRANSCRIPT_VERSION,
    }
}

/// Merchant-only transcript (`buildMerchantReportAuthoringTranscript`).
#[must_use]
pub fn build_merchant_report_authoring_transcript(
    host: &ReportHost,
    catalog: &Catalog,
    transcript_catalog: &TranscriptCatalog,
    options: &ReportTranscriptOptions,
) -> TranscriptResult {
    let mut options = options.clone();
    options.merchant_mode = true;
    build_report_authoring_transcript(host, catalog, transcript_catalog, &options)
}

/// Merchant transcript from the released merchant host catalogue (`merchant_catalog.json`).
///
/// This is the catalogue the admin merchant-report migration prompt embeds; the merchant Studio
/// route builds the same transcript from its own host configuration.
#[must_use]
pub fn build_released_merchant_report_authoring_transcript(
    options: &ReportTranscriptOptions,
) -> TranscriptResult {
    let snapshot = merchant_snapshot();
    build_merchant_report_authoring_transcript(
        &snapshot.host,
        &snapshot.catalog,
        TranscriptCatalog::merchant_released(),
        options,
    )
}

fn selected_models<'a>(
    catalog: &'a Catalog,
    transcript_catalog: &'a TranscriptCatalog,
    options: &ReportTranscriptOptions,
) -> Vec<(&'a CatalogModel, Option<&'a TranscriptModel>)> {
    let domain_filter: Option<HashSet<Domain>> = if options.domains.is_empty() {
        None
    } else {
        Some(options.domains.iter().copied().collect())
    };
    let model_filter: Option<HashSet<&str>> = if options.model_names.is_empty() {
        None
    } else {
        Some(options.model_names.iter().map(String::as_str).collect())
    };
    let keep = |model: &CatalogModel| {
        crate::authority::is_reportable_model(&model.table_name)
            && domain_filter
                .as_ref()
                .is_none_or(|domains| domains.contains(&model.domain))
            && model_filter
                .as_ref()
                .is_none_or(|models| models.contains(model.table_name.as_str()))
            && model
                .columns
                .values()
                .any(|column| column.sensitivity != Sensitivity::ForbiddenSecret)
    };

    let mut selected: Vec<(&CatalogModel, Option<&TranscriptModel>)> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for meta in transcript_catalog.models() {
        let Some(model) = catalog.models.get(&meta.table_name) else {
            continue;
        };
        if !keep(model) {
            continue;
        }
        seen.insert(model.table_name.as_str());
        selected.push((model, Some(meta)));
    }
    // A catalogue model added after the last metadata release still renders (sorted by the
    // catalogue and without pinned flags) instead of silently disappearing; the generator's
    // `--check` gate fails before this can ship.
    for (table_name, model) in &catalog.models {
        if seen.contains(table_name.as_str()) || !keep(model) {
            continue;
        }
        selected.push((model, None));
    }
    selected
}

fn fallback_metadata(model: &CatalogModel) -> TranscriptModel {
    TranscriptModel {
        table_name: model.table_name.clone(),
        columns: model
            .columns
            .values()
            .map(|column| TranscriptColumn {
                name: column.name.clone(),
                indexed: false,
                // Unknown nullability renders no `NOT NULL` claim.
                nullable: true,
            })
            .collect(),
        relations: model.relations.keys().cloned().collect(),
        partitioned_by: None,
        mandatory_filters: Vec::new(),
        require_indexed_filter: false,
    }
}

/// `buildChromeAuthoringTranscript`.
#[must_use]
pub fn build_chrome_authoring_transcript(
    host: &ReportHost,
    options: &ChromeTranscriptOptions,
) -> TranscriptResult {
    let generated_at_iso = iso_millis(options.generated_at.unwrap_or_else(Utc::now));
    let merchant_mode = options.merchant_mode;
    let mut lines: Vec<String> = vec![
        format!(
            "# {} — {} AI Authoring Transcript (v{REPORT_CHROME_TRANSCRIPT_VERSION})",
            host.institution_name,
            if merchant_mode {
                "Merchant Report Branding"
            } else {
                "Report Header/Footer (Chrome)"
            }
        ),
        format!(
            "Generated: `{generated_at_iso}` | Default Currency: `{}`",
            host.default_currency
        ),
        String::new(),
        "## 1. Your Role & Output Instructions".to_owned(),
        format!(
            "You are generating a reusable **Report Chrome Spec** (`spec_kind: \"REPORT_CHROME\"`, `spec_version: \"{}\"`) for a report header or footer. Output ONLY valid JSON.",
            crate::version::REPORT_CHROME_SPEC_VERSION
        ),
        "- **MANDATORY BILINGUAL RULE:** Always include complete `i18n.locales.en` and `i18n.locales.ar` dictionaries. Every `{{$t.key}}` token used in `template.html` must exist in every locale.".to_owned(),
        "- Use only safe layout HTML (`div`, `span`, `table`, `img`, `svg`). Never include scripts, event handlers, iframes or external URLs.".to_owned(),
        "- Images must be declared in `required_assets` and referenced as `asset://asset_key` in the template.".to_owned(),
        "- Page counters use `<span class=\"report-page-number\"></span>` and `<span class=\"report-total-pages\"></span>`; they are bound by CSS Paged Media `counter(page)`/`counter(pages)`.".to_owned(),
        "- The first top-level element of `template.html` fills the configured `height_mm` slot. Use one root wrapper (usually a flex row) and do not rely on a parent min-height.".to_owned(),
        "- `periodSummary` and `generatedAtFormatted` are localized by the renderer; do not pre-format ISO strings in the template.".to_owned(),
        "- `defaultCurrency` is the host default currency (for example LYD); use it only when the header/footer design calls for it.".to_owned(),
    ];
    if merchant_mode {
        lines.extend([
            "- This is merchant-owned branding. Use `merchantTradeName`, `merchantLegalName` or `merchantDisplayName` for the company identity; these are injected from the authenticated merchant profile and cannot be spoofed by report inputs.".to_owned(),
            "- Upload the company logo as a flat image asset and reference it as `asset://logo_asset_key`. Do not use external/data URLs.".to_owned(),
            "- When the merchant publishes this as a default, it applies to the merchant's own reports that use `GLOBAL_DEFAULT`. Platform templates keep platform chrome.".to_owned(),
            "- If merchant report assets are disabled by platform policy, author a text-only chrome with an empty `required_assets` array.".to_owned(),
        ]);
    }
    lines.extend([
        String::new(),
        "## 2. Available Variables".to_owned(),
        crate::chrome::CHROME_VARIABLES
            .iter()
            .map(|variable| format!("- `{{{{{variable}}}}}`"))
            .collect::<Vec<_>>()
            .join("\n"),
        String::new(),
        "## 3. Chrome Spec Schema".to_owned(),
        "```json".to_owned(),
        pretty_json(&render::chrome_example()),
        "```".to_owned(),
        String::new(),
        "## 4. Chrome Field Reference".to_owned(),
        "- `chrome`: `code` (kebab-case), `name`, `chrome_type` (HEADER | FOOTER), optional `description`, `height_mm` (8-45), `show_on_first_page`, `border_style` (NONE, THIN_RULE, DOUBLE_BANK_RULE, ACCENT_BAND).".to_owned(),
        "- `chrome.accent_band` (optional): `position` (TOP | BOTTOM), `height_mm` (0.5-6), `radius_mm` (0-3), and 2-6 `segments` with `color` (#RRGGBB) and `width_percent`. This draws a hard-stop multi-color band and takes precedence over `border_style`.".to_owned(),
        "- For a multi-color bottom border always use `accent_band`; do not try to emulate it with a single `border_style`. For a single-color rule use `border_style`. Advanced custom decoration may use `template.scoped_css` with namespaced classes; no external URLs, scripts or imports.".to_owned(),
        "- `required_assets[]`: `asset_key`, flat `file_name`, `mime_type` (image/png, image/jpeg, image/webp, image/svg+xml), `alt_i18n_key`, optional `max_width_mm`/`max_height_mm`. Reference as `asset://asset_key`.".to_owned(),
        "- `i18n`: `default_locale` and complete `locales.en` + `locales.ar` dictionaries. Every `{{$t.key}}` and every `alt_i18n_key` must exist in every locale.".to_owned(),
        "- `template`: sanitized `html`, `scoped_css`, and `used_variables`. Allowed variables are listed in section 2. Use page counters exactly as described in section 1. Every variable used in the template must be listed in `used_variables`.".to_owned(),
        "- `show_on_first_page=false` suppresses this header/footer on page 1. `height_mm` is the chrome slot height; `border_style` draws a simple rule and `accent_band` draws a multi-color band.".to_owned(),
        String::new(),
        "## 5. Multi-color band example".to_owned(),
        "```json".to_owned(),
        pretty_json(&render::accent_band_example()),
        "```".to_owned(),
        "This is the institutional header band: teal 58%, green 26%, orange 16%. Set `chrome.border_style` to `\"NONE\"` when using it.".to_owned(),
        String::new(),
        "## 6. Page Layout Integration".to_owned(),
        "A report selects this chrome with `page_layout.header_mode/footer_mode` = `GLOBAL_DEFAULT`, `SPECIFIC_CHROME_CODE` (with `header_chrome_code`/`footer_chrome_code`), `INLINE_SPEC`, or `NONE`.".to_owned(),
        if merchant_mode {
            "For merchant-owned reports, `GLOBAL_DEFAULT` resolves the merchant default first and then the platform global default. Platform-provided templates always use platform chrome.".to_owned()
        } else {
            "Only one published HEADER and one published FOOTER can be the platform global default at a time.".to_owned()
        },
        String::new(),
        "## 7. Version Provenance".to_owned(),
        format!(
            "Engine version: `{REPORT_ENGINE_VERSION}` | Chrome spec version: `{}` | Chrome transcript version: `{REPORT_CHROME_TRANSCRIPT_VERSION}`",
            crate::version::REPORT_CHROME_SPEC_VERSION
        ),
    ]);

    TranscriptResult {
        filename: format!("chrome-engine-ai-transcript-v{REPORT_CHROME_TRANSCRIPT_VERSION}.md"),
        content_type: "text/markdown",
        markdown: lines.join("\n"),
        spec_version: crate::version::REPORT_CHROME_SPEC_VERSION,
        engine_version: REPORT_ENGINE_VERSION,
        transcript_version: REPORT_CHROME_TRANSCRIPT_VERSION,
    }
}

/// The `GET /report-engine/transcript` query (raw values, as Express supplies them).
///
/// The route reads the four parameters from its query map; the builder accepts the raw strings so
/// the filter semantics live in one place.
#[derive(Debug, Clone, Copy, Default)]
pub struct TranscriptRequest<'a> {
    /// `kind` (`REPORT` by default; `CHROME` selects the chrome transcript).
    pub kind: Option<&'a str>,
    /// `domains` (comma-separated, case-insensitive, unknown values ignored).
    pub domains: Option<&'a str>,
    /// `models` (comma-separated table names, case-sensitive, empty entries ignored).
    pub models: Option<&'a str>,
    /// `brief` (truncated to 2000 UTF-16 units like `String#slice`).
    pub brief: Option<&'a str>,
    /// Test/replay hook for `Generated:`; the HTTP route leaves it unset (the request time).
    pub generated_at: Option<DateTime<Utc>>,
}

/// `parseDomainFilter`: split, trim, uppercase, keep the allowed eight.
#[must_use]
pub fn parse_domain_filter(raw: &str) -> Vec<Domain> {
    raw.split(',')
        .filter_map(|part| parse_domain(part.trim().to_ascii_uppercase().as_str()))
        .collect()
}

/// `parseModelFilter`: split, trim, drop empty entries (case is preserved like the TS builder).
#[must_use]
pub fn parse_model_filter(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `String(value).slice(0, max)` on UTF-16 code units, never splitting a surrogate pair.
#[must_use]
pub fn js_slice(value: &str, max_units: usize) -> String {
    let mut units = 0usize;
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        let width = character.len_utf16();
        if units + width > max_units {
            break;
        }
        units += width;
        output.push(character);
    }
    output
}

/// `GET /report-engine/transcript`: kind selection plus the report filters.
#[must_use]
pub fn build_admin_transcript(
    host: &ReportHost,
    catalog: &Catalog,
    transcript_catalog: &TranscriptCatalog,
    request: &TranscriptRequest<'_>,
) -> TranscriptResult {
    let kind = request.kind.unwrap_or("REPORT").to_ascii_uppercase();
    if kind == "CHROME" {
        return build_chrome_authoring_transcript(
            host,
            &ChromeTranscriptOptions {
                generated_at: request.generated_at,
                merchant_mode: false,
            },
        );
    }
    let options = ReportTranscriptOptions {
        domains: request.domains.map(parse_domain_filter).unwrap_or_default(),
        model_names: request.models.map(parse_model_filter).unwrap_or_default(),
        brief: request
            .brief
            .map(|brief| js_slice(brief, TRANSCRIPT_BRIEF_MAX_UNITS)),
        generated_at: request.generated_at,
        ..ReportTranscriptOptions::default()
    };
    build_report_authoring_transcript(host, catalog, transcript_catalog, &options)
}

fn iso_millis(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The epoch used by the committed snapshots (`1970-01-01T00:00:00.000Z`).
#[must_use]
pub fn snapshot_generated_at() -> DateTime<Utc> {
    DateTime::from_timestamp(0, 0).unwrap_or_else(Utc::now)
}

/// The closed input-type vocabulary, exposed for the spec importer/tests.
#[must_use]
pub fn input_types() -> &'static [&'static str] {
    &REPORT_INPUT_TYPES
}

/// The transcript limits, exposed for prompt text consumers and tests.
#[must_use]
pub fn limits() -> Value {
    json!({
        "inputs": Limits::INPUTS,
        "datasets": Limits::DATASETS,
        "transforms": Limits::TRANSFORMS,
        "sections": Limits::SECTIONS,
        "joinsPerDataset": Limits::JOINS_PER_DATASET,
        "selectFieldsPerDataset": Limits::SELECT_FIELDS_PER_DATASET,
        "windowFieldsPerDataset": Limits::WINDOW_FIELDS_PER_DATASET,
        "groupByPerDataset": Limits::GROUP_BY_PER_DATASET,
        "havingPerDataset": Limits::HAVING_PER_DATASET,
        "orderByPerDataset": Limits::ORDER_BY_PER_DATASET,
        "rowsPerDataset": Limits::ROWS_PER_DATASET,
        "tableColumns": Limits::TABLE_COLUMNS,
        "kpiCards": Limits::KPI_CARDS,
        "chartSeries": Limits::CHART_SERIES,
        "vectorNodes": Limits::VECTOR_NODES,
        "vectorEdges": Limits::VECTOR_EDGES,
        "requiredAssets": Limits::REQUIRED_ASSETS,
        "inputKeyMax": Limits::INPUT_KEY_MAX,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{CatalogColumn, CatalogModel, Sensitivity};
    use crate::host::ReportHost;

    fn tiny_catalog() -> Catalog {
        let mut catalog = Catalog::new();
        let mut merchants = CatalogModel::new("merchants", "merchants", Domain::Merchants);
        merchants.columns.insert(
            "id".to_owned(),
            CatalogColumn {
                column_type: Some("uuid".to_owned()),
                ..CatalogColumn::new("id", Sensitivity::Internal)
            },
        );
        merchants.columns.insert(
            "support_email".to_owned(),
            CatalogColumn::new("support_email", Sensitivity::PiiMasked)
                .with_redaction("MASK_MIDDLE"),
        );
        merchants.required_authorities = vec!["merchant:read".to_owned()];
        merchants.merchant_scopable = Some(crate::authority::MerchantScopable {
            merchant_id_column: "id".to_owned(),
            application_id_column: None,
        });
        let mut payments =
            CatalogModel::new("payment_attempts", "payment_attempts", Domain::Payments);
        payments.columns.insert(
            "status".to_owned(),
            CatalogColumn {
                enum_name: Some("AttemptStatus".to_owned()),
                column_type: Some("enum".to_owned()),
                ..CatalogColumn::new("status", Sensitivity::Public)
            },
        );
        payments.columns.insert(
            "total_amount_minor".to_owned(),
            CatalogColumn {
                column_type: Some("bigint".to_owned()),
                minor_unit_scale: Some(1000),
                ..CatalogColumn::new("total_amount_minor", Sensitivity::Internal)
            },
        );
        payments.required_authorities = vec!["merchant:read".to_owned()];
        payments.relations.insert(
            "merchant".to_owned(),
            crate::authority::CatalogRelation::new("merchant", "merchants", "merchant_id", "id"),
        );
        catalog.enums.insert(
            "AttemptStatus".to_owned(),
            vec!["SUCCEEDED".to_owned(), "FAILED".to_owned()],
        );
        catalog = catalog.with_model(merchants).with_model(payments);
        catalog
    }

    fn tiny_metadata() -> TranscriptCatalog {
        TranscriptCatalog::parse(
            r#"{"models":[
                {"table_name":"merchants","columns":[{"name":"id","indexed":true},{"name":"support_email","nullable":true}],"relations":[],"require_indexed_filter":false},
                {"table_name":"payment_attempts","columns":[{"name":"status","nullable":false},{"name":"total_amount_minor","nullable":false}],"relations":["merchant"],"mandatory_filters":[{"column":"created_at","allowed_operators":["between","gte_lte"],"max_date_range_days":180,"rationale":"attempts range"}],"require_indexed_filter":true}
            ]}"#,
        )
        .expect("metadata")
    }

    #[test]
    fn the_model_block_renders_flags_enums_and_notes() {
        let catalog = tiny_catalog();
        let metadata = tiny_metadata();
        let host = ReportHost::default();
        let result = build_report_authoring_transcript(
            &host,
            &catalog,
            &metadata,
            &ReportTranscriptOptions {
                generated_at: Some(snapshot_generated_at()),
                ..ReportTranscriptOptions::default()
            },
        );
        assert_eq!(result.filename, "report-engine-ai-transcript-v1.1.md");
        assert!(result.markdown.starts_with(
            "# Libyan National Payment Gateway — Dynamic Report Engine AI Authoring Transcript (v1.1)\nGenerated: `1970-01-01T00:00:00.000Z` | Default Currency: `LYD` | Default Timezone: `Africa/Tripoli` | Spec version: `1.0`"
        ));
        assert!(result
            .markdown
            .contains("- `MERCHANTS`: `merchants`\n- `PAYMENTS`: `payment_attempts`"));
        assert!(result.markdown.contains(
            "### `merchants` — MERCHANTS\n- Access: authorities `merchant:read`\n- Merchant scopable: filter `id` by `report.merchant_scope_input_key`.\n- Columns:\n  - `id` (uuid; INDEXED, NOT NULL)"
        ), "{}", result.markdown);
        assert!(result
            .markdown
            .contains("  - `support_email` (string; PII_MASKED)"));
        assert!(result
            .markdown
            .contains("### `payment_attempts` — PAYMENTS"));
        assert!(result.markdown.contains(
            "  - **MANDATORY:** filter `created_at` with op `between` or `gte`+`lte` pair; range <= 180 days. attempts range"
        ));
        assert!(result.markdown.contains(
            "- **INDEXED FILTER REQUIRED:** include at least one predicate on an INDEXED column."
        ));
        assert!(result
            .markdown
            .contains("  - `status` (enum:AttemptStatus {SUCCEEDED | FAILED}; NOT NULL)"));
        assert!(result
            .markdown
            .contains("  - `total_amount_minor` (bigint; minor scale 1000, NOT NULL)"));
        assert!(result.markdown.contains(
            "- Relations (for joins):\n  - `merchant` -> `merchants` (undefined; `merchant_id = id`)"
        ));
        assert!(result
            .markdown
            .contains("## 10. Complete Bilingual Example"));
        assert!(
            result
                .markdown
                .ends_with("## 11. Minimal Top-10 Example (back-office)\n```json\n")
                || result
                    .markdown
                    .contains("## 11. Minimal Top-10 Example (back-office)")
        );
    }

    #[test]
    fn filters_keep_the_released_order_and_merchant_mode_changes_access() {
        let catalog = tiny_catalog();
        let metadata = tiny_metadata();
        let host = ReportHost::default();
        let merchant = build_report_authoring_transcript(
            &host,
            &catalog,
            &metadata,
            &ReportTranscriptOptions {
                merchant_mode: true,
                generated_at: Some(snapshot_generated_at()),
                ..ReportTranscriptOptions::default()
            },
        );
        assert!(merchant.markdown.starts_with(
            "# Libyan National Payment Gateway — Merchant Report Authoring Transcript (v1.1)"
        ));
        assert!(merchant
            .markdown
            .contains("### `merchants` — MERCHANTS\n- Access: merchant-scoped"));
        assert!(merchant
            .markdown
            .contains("- **Merchant assets are ENABLED by platform policy**"));
        assert!(merchant
            .markdown
            .contains("- The engine injects the merchant predicate."));

        let no_assets = build_report_authoring_transcript(
            &host,
            &catalog,
            &metadata,
            &ReportTranscriptOptions {
                merchant_mode: true,
                merchant_assets_enabled: false,
                ..ReportTranscriptOptions::default()
            },
        );
        assert!(no_assets
            .markdown
            .contains("- **Merchant assets are DISABLED by platform policy:**"));

        let filtered = build_report_authoring_transcript(
            &host,
            &catalog,
            &metadata,
            &ReportTranscriptOptions {
                domains: vec![Domain::Payments],
                model_names: vec!["payment_attempts".to_owned()],
                ..ReportTranscriptOptions::default()
            },
        );
        assert!(filtered
            .markdown
            .contains("- `PAYMENTS`: `payment_attempts`"));
        assert!(!filtered.markdown.contains("### `merchants`"));
    }

    #[test]
    fn the_route_filter_parses_like_the_ts_handler() {
        assert_eq!(
            parse_domain_filter(" payments , MERCHANTS,nope, ,ledger "),
            vec![Domain::Payments, Domain::Merchants, Domain::Ledger]
        );
        assert_eq!(
            parse_model_filter(" payment_attempts , ,merchants, "),
            vec!["payment_attempts".to_owned(), "merchants".to_owned()]
        );
        assert_eq!(js_slice("abcdef", 3), "abc");
        assert_eq!(js_slice("a😀b", 3), "a😀");
        assert_eq!(js_slice("a😀b", 2), "a");
        let long = "x".repeat(2500);
        assert_eq!(js_slice(&long, TRANSCRIPT_BRIEF_MAX_UNITS).len(), 2000);

        let catalog = tiny_catalog();
        let metadata = tiny_metadata();
        let host = ReportHost::default();
        let chrome = build_admin_transcript(
            &host,
            &catalog,
            &metadata,
            &TranscriptRequest {
                kind: Some("chrome"),
                domains: Some("PAYMENTS"),
                models: Some("payment_attempts"),
                brief: Some("ignored"),
                generated_at: Some(snapshot_generated_at()),
            },
        );
        assert_eq!(chrome.filename, "chrome-engine-ai-transcript-v1.1.md");
        assert!(chrome
            .markdown
            .starts_with("# Libyan National Payment Gateway — Report Header/Footer (Chrome) AI Authoring Transcript (v1.1)"));
        let report = build_admin_transcript(
            &host,
            &catalog,
            &metadata,
            &TranscriptRequest {
                kind: Some("report"),
                domains: Some("paymentS"),
                ..TranscriptRequest::default()
            },
        );
        assert!(report.markdown.contains("- `PAYMENTS`: `payment_attempts`"));
    }

    #[test]
    fn the_chrome_transcript_lists_the_closed_variables_and_version_line() {
        let host = ReportHost::default();
        let result = build_chrome_authoring_transcript(
            &host,
            &ChromeTranscriptOptions {
                generated_at: Some(snapshot_generated_at()),
                merchant_mode: false,
            },
        );
        assert_eq!(result.spec_version, "1.0");
        assert_eq!(result.transcript_version, "1.1");
        assert!(result
            .markdown
            .ends_with("Engine version: `1.0.0` | Chrome spec version: `1.0` | Chrome transcript version: `1.1`"));
        for variable in crate::chrome::CHROME_VARIABLES {
            assert!(result.markdown.contains(&format!("- `{{{{{variable}}}}}`")));
        }
        assert!(result
            .markdown
            .contains("Only one published HEADER and one published FOOTER"));
        let merchant = build_chrome_authoring_transcript(
            &host,
            &ChromeTranscriptOptions {
                generated_at: Some(snapshot_generated_at()),
                merchant_mode: true,
            },
        );
        assert!(merchant
            .markdown
            .starts_with("# Libyan National Payment Gateway — Merchant Report Branding AI Authoring Transcript (v1.1)"));
        assert!(merchant.markdown.contains(
            "For merchant-owned reports, `GLOBAL_DEFAULT` resolves the merchant default"
        ));
    }

    #[test]
    fn the_helpers_expose_the_closed_vocabularies() {
        assert_eq!(input_types().len(), 13);
        assert_eq!(limits()["datasets"], 64);
        assert_eq!(limits()["merchantSections"], Value::Null);
        assert_eq!(TRANSCRIPT_ALLOWED_DOMAINS.len(), 8);
    }
}
