//! Pinned catalogue metadata for the authoring transcripts.
//!
//! `ReportTranscriptBuilder.ts` renders the model catalog from the TypeScript `CatalogModelDef`
//! fields that the committed `admin_report_catalog.json` projection drops: the Prisma model/column/
//! relation order, the per-column `indexed`/`nullable` flags, `partitionedBy` and
//! `optimizationRule`. This module carries those fields as a released artefact:
//!
//! - `catalog_metadata.json` — the 123 staff models, generated from
//!   `core-back/engine/reportStudio/schemaCatalog.ts` (`buildSchemaCatalog()`);
//! - `merchant_catalog.json` — the six merchant models plus the merchant host catalogue
//!   (`HostSnapshot` shape) generated from `createMerchantReportHostConfig()`.
//!
//! Both files are produced by `backend-rs/tools/report-transcripts/gen.ts`; `--check` in CI
//! proves they are current. [`TranscriptCatalog::released`] is what the admin transcript route
//! uses; [`super::merchant_snapshot`] is the merchant host the admin oversight prompt embeds.
//!
//! Rendering details (column type, enum values, sensitivity, minor-unit scale, authorities and
//! relations) still come from the live [`crate::host`]/[`crate::authority::Catalog`]: this module
//! only pins what the catalogue projection cannot represent.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;

use crate::host::HostSnapshot;

/// The staff transcript metadata, embedded at build time.
const RELEASED_METADATA: &str = include_str!("catalog_metadata.json");
/// The merchant host catalogue plus its transcript metadata.
const MERCHANT_CATALOG: &str = include_str!("merchant_catalog.json");

/// One column in the released transcript order.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TranscriptColumn {
    /// The DSL column name.
    pub name: String,
    /// `CatalogColumnDef.indexed` (rendered as `INDEXED`).
    #[serde(default)]
    pub indexed: bool,
    /// `CatalogColumnDef.nullable` (`NOT NULL` is rendered when false).
    #[serde(default)]
    pub nullable: bool,
}

/// One `optimizationRule.mandatoryFilterColumns` entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MandatoryFilter {
    /// The column that must carry a bounded predicate.
    pub column: String,
    /// `between`, `gte_lte`, or another operator list.
    #[serde(default)]
    pub allowed_operators: Vec<String>,
    /// `maxDateRangeDays` (rendered as `range <= N days`).
    #[serde(default, alias = "maxDateRangeDays")]
    pub max_date_range_days: Option<u32>,
    /// The rationale rendered after the operator list.
    #[serde(default)]
    pub rationale: String,
}

/// One model in the released transcript order.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TranscriptModel {
    /// The reportable table name.
    pub table_name: String,
    /// Columns in Prisma declaration order (including the synthetic minor-unit columns).
    pub columns: Vec<TranscriptColumn>,
    /// Relation names in Prisma declaration order.
    #[serde(default)]
    pub relations: Vec<String>,
    /// `partitionedBy`, rendered as `PARTITIONED BY`.
    #[serde(default)]
    pub partitioned_by: Option<String>,
    /// Mandatory bounded-filter rules.
    #[serde(default)]
    pub mandatory_filters: Vec<MandatoryFilter>,
    /// `optimizationRule.requireIndexedFilter`.
    #[serde(default)]
    pub require_indexed_filter: bool,
}

/// Why a released metadata file could not be parsed.
#[derive(Debug, thiserror::Error)]
pub enum TranscriptCatalogError {
    /// The file is not valid JSON or does not match the metadata shape.
    #[error("transcript catalogue JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    /// The file has no `models` array (nor a `transcript.models` array).
    #[error("transcript catalogue has no models array")]
    MissingModels,
}

/// The ordered catalogue metadata the transcript renderer needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscriptCatalog {
    models: Vec<TranscriptModel>,
    index: HashMap<String, usize>,
}

impl TranscriptCatalog {
    /// Parses a metadata file.
    ///
    /// A top-level `{"models": [ ... ]}` object is accepted directly; a host catalogue with
    /// `{"models": { ... }}` must carry its transcript metadata under `transcript.models`
    /// (`merchant_catalog.json` does).
    ///
    /// # Errors
    ///
    /// Returns [`TranscriptCatalogError`] when the JSON is invalid or no model array exists.
    pub fn parse(raw: &str) -> Result<Self, TranscriptCatalogError> {
        let value: Value = serde_json::from_str(raw)?;
        let block = value.get("transcript").unwrap_or(&value);
        let models = block
            .get("models")
            .cloned()
            .ok_or(TranscriptCatalogError::MissingModels)?;
        if !models.is_array() {
            return Err(TranscriptCatalogError::MissingModels);
        }
        let models: Vec<TranscriptModel> = serde_json::from_value(models)?;
        let index = models
            .iter()
            .enumerate()
            .map(|(position, model)| (model.table_name.clone(), position))
            .collect();
        Ok(Self { models, index })
    }

    /// The released staff metadata (123 models).
    ///
    /// A malformed embedded file yields an empty catalogue rather than a panic; the crate test
    /// `released_transcript_metadata_is_loaded` fails in that case, so it cannot ship silently.
    #[must_use]
    pub fn released() -> &'static Self {
        static CELL: OnceLock<TranscriptCatalog> = OnceLock::new();
        CELL.get_or_init(|| TranscriptCatalog::parse(RELEASED_METADATA).unwrap_or_default())
    }

    /// The released merchant metadata (six models, merchant declaration order).
    #[must_use]
    pub fn merchant_released() -> &'static Self {
        static CELL: OnceLock<TranscriptCatalog> = OnceLock::new();
        CELL.get_or_init(|| TranscriptCatalog::parse(MERCHANT_CATALOG).unwrap_or_default())
    }

    /// Models in the released order.
    #[must_use]
    pub fn models(&self) -> &[TranscriptModel] {
        &self.models
    }

    /// One model by table name.
    #[must_use]
    pub fn get(&self, table_name: &str) -> Option<&TranscriptModel> {
        self.index
            .get(table_name)
            .and_then(|position| self.models.get(*position))
    }

    /// True when no model metadata was loaded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }
}

/// The merchant host catalogue (`createMerchantReportHostConfig()` models and enums).
#[must_use]
pub fn merchant_snapshot() -> &'static HostSnapshot {
    static SNAPSHOT: OnceLock<HostSnapshot> = OnceLock::new();
    SNAPSHOT.get_or_init(|| HostSnapshot::parse(MERCHANT_CATALOG))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_transcript_metadata_is_loaded() {
        let catalog = TranscriptCatalog::released();
        assert_eq!(catalog.models().len(), 123);
        assert_eq!(catalog.models()[0].table_name, "merchants");
        let attempts = catalog.get("payment_attempts").expect("payment_attempts");
        assert!(attempts.require_indexed_filter);
        assert_eq!(attempts.mandatory_filters[0].column.as_str(), "created_at");
        assert_eq!(attempts.mandatory_filters[0].max_date_range_days, Some(180));
        let journal_lines = catalog.get("journal_lines").expect("journal_lines");
        assert_eq!(journal_lines.partitioned_by.as_deref(), Some("created_at"));
        let amount_minor = journal_lines
            .columns
            .iter()
            .find(|column| column.name == "amount_minor")
            .expect("amount_minor");
        assert!(!amount_minor.indexed);
        assert!(!amount_minor.nullable);
        let id = attempts
            .columns
            .iter()
            .find(|column| column.name == "id")
            .expect("id");
        assert!(id.indexed);
    }

    #[test]
    fn merchant_metadata_is_the_six_model_allow_list() {
        let catalog = TranscriptCatalog::merchant_released();
        let names: Vec<&str> = catalog
            .models()
            .iter()
            .map(|model| model.table_name.as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "merchants",
                "applications",
                "wallets",
                "payment_attempts",
                "cashout_requests",
                "rm_merchant_daily_stats",
            ]
        );
        let snapshot = merchant_snapshot();
        assert_eq!(snapshot.catalog.models.len(), 6);
        assert_eq!(
            snapshot.host.merchant_view().institution_name,
            "Libyan National Payment Gateway"
        );
        assert!(snapshot.catalog.enums.contains_key("MerchantStatus"));
    }

    #[test]
    fn parse_accepts_the_two_shapes_and_rejects_garbage() {
        let direct = TranscriptCatalog::parse(
            r#"{"models":[{"table_name":"t","columns":[{"name":"id","indexed":true}]}]}"#,
        )
        .expect("direct shape");
        assert_eq!(direct.models().len(), 1);
        assert!(!direct.models()[0].columns[0].nullable);

        let nested = TranscriptCatalog::parse(
            r#"{"models":{"t":{}},"transcript":{"models":[{"table_name":"t","columns":[]}]}}"#,
        )
        .expect("nested shape");
        assert_eq!(nested.models().len(), 1);

        assert!(matches!(
            TranscriptCatalog::parse(r#"{"models":{"t":{}}}"#),
            Err(TranscriptCatalogError::MissingModels)
        ));
        assert!(matches!(
            TranscriptCatalog::parse("not json"),
            Err(TranscriptCatalogError::Json(_))
        ));
    }
}
