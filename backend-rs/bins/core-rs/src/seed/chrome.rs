//! Default report chrome seeding and the startup reconciliation.
//!
//! Port of `core-back/engine/reportStudio/seedDefaultChromeSpecs.ts` and
//! `core-back/engine/reportStudio/reconcileChromeDefaults.ts`.
//!
//! The two released chrome specs (institutional bilingual header/footer v1) are committed as the
//! byte-exact JSON produced by the TypeScript seed, together with the `spec_sha256` the TS row
//! stores (`sha256(JSON.stringify(spec))`). [`crate::seed::data`] verifies those digests.
//!
//! Seeding rules copied from TS:
//! * a row that already exists is updated (name, engine/spec/transcript versions, locales, spec and
//!   hash) but its `status` and `is_default_global` are never touched, so a re-run cannot
//!   un-archive seeded chrome or steal the global default back from an operator's choice;
//! * a new row becomes the global default only when no other published default of that
//!   `chrome_type` exists;
//! * the two rows are written in one transaction.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::seed::data::{CHROME_FOOTER, CHROME_HEADER};
use crate::seed::SeedError;

/// `REPORT_ENGINE_VERSION` (`pg-report-engine::version`).
pub const ENGINE_VERSION: &str = pg_report_engine::version::REPORT_ENGINE_VERSION;
/// `REPORT_CHROME_SPEC_VERSION`.
pub const SPEC_VERSION: &str = pg_report_engine::version::REPORT_CHROME_SPEC_VERSION;
/// `REPORT_CHROME_TRANSCRIPT_VERSION`.
pub const TRANSCRIPT_VERSION: &str = pg_report_engine::version::REPORT_CHROME_TRANSCRIPT_VERSION;

/// One committed chrome snapshot: the spec plus the hash the seed stores.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeSnapshot {
    pub spec: Value,
    pub spec_sha256: String,
    pub supported_locales: Vec<String>,
}

/// The two default chrome snapshots, header first (the TS loop order).
///
/// # Errors
/// Returns [`SeedError::Data`] when a committed snapshot is malformed or its recorded hash does not
/// match the spec bytes.
pub fn defaults() -> Result<Vec<ChromeSnapshot>, SeedError> {
    let mut out = Vec::with_capacity(2);
    for body in [CHROME_HEADER, CHROME_FOOTER] {
        let snapshot: ChromeSnapshot = serde_json::from_str(body).map_err(|error| {
            SeedError::Data(format!("seed data/chrome snapshot is malformed: {error}"))
        })?;
        let compact = serde_json::to_string(&snapshot.spec)
            .map_err(|error| SeedError::Data(format!("seed chrome spec: {error}")))?;
        let actual = pg_crypto::sha256_hex(compact.as_bytes());
        if actual != snapshot.spec_sha256 {
            return Err(SeedError::Data(format!(
                "seed chrome spec hash mismatch (recorded {}, computed {actual})",
                snapshot.spec_sha256
            )));
        }
        out.push(snapshot);
    }
    Ok(out)
}

fn string_at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    current.as_str()
}

/// The `chrome_type` of a snapshot (`HEADER` / `FOOTER`).
///
/// # Errors
/// Returns [`SeedError::Data`] when the snapshot has no recognised chrome type.
pub fn chrome_type(snapshot: &ChromeSnapshot) -> Result<&'static str, SeedError> {
    match string_at(&snapshot.spec, &["chrome", "chrome_type"]) {
        Some("HEADER") => Ok("HEADER"),
        Some("FOOTER") => Ok("FOOTER"),
        other => Err(SeedError::Data(format!(
            "seed chrome spec has an unknown chrome_type {other:?}"
        ))),
    }
}

/// The seeded chrome code (`chrome.code`).
///
/// # Errors
/// Returns [`SeedError::Data`] when the code is missing.
pub fn chrome_code(snapshot: &ChromeSnapshot) -> Result<&str, SeedError> {
    string_at(&snapshot.spec, &["chrome", "code"])
        .ok_or_else(|| SeedError::Data("seed chrome spec has no chrome.code".to_owned()))
}

fn chrome_name(snapshot: &ChromeSnapshot) -> Result<&str, SeedError> {
    string_at(&snapshot.spec, &["chrome", "name"])
        .ok_or_else(|| SeedError::Data("seed chrome spec has no chrome.name".to_owned()))
}

/// Seeds (or refreshes) the two default chrome specs.
///
/// `created_by_user_id` is the `security-admin@payment-gateway.internal` row, exactly as
/// `prisma/seed.ts` resolves it.
///
/// # Errors
/// Returns a [`SeedError`] on a database error or an inconsistent snapshot.
pub async fn seed_default_chrome_specs(
    pool: &PgPool,
    created_by_user_id: Uuid,
) -> Result<u64, SeedError> {
    let snapshots = defaults()?;
    let mut transaction = pool.begin().await?;

    for snapshot in &snapshots {
        let code = chrome_code(snapshot)?;
        let name = chrome_name(snapshot)?;
        let chrome_type = chrome_type(snapshot)?;
        let spec_json = serde_json::to_string(&snapshot.spec)
            .map_err(|error| SeedError::Data(format!("seed chrome spec: {error}")))?;

        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM report_chrome_specs WHERE code = $1 AND version = 1",
        )
        .bind(code)
        .fetch_optional(&mut *transaction)
        .await?;
        let other_default = if existing.is_some() {
            false
        } else {
            sqlx::query_scalar::<_, i64>(
                "SELECT 1::bigint FROM report_chrome_specs \
                 WHERE chrome_type = $1::\"ReportChromeType\" AND is_default_global = true \
                   AND status = 'PUBLISHED' LIMIT 1",
            )
            .bind(chrome_type)
            .fetch_optional(&mut *transaction)
            .await?
            .is_some()
        };

        sqlx::query(
            r#"INSERT INTO report_chrome_specs
                 (id, code, version, name, chrome_type, status, is_default_global,
                  engine_version, spec_schema_version, authoring_transcript_version,
                  supported_locales, spec_json, spec_sha256, created_by_user_id, updated_at)
               VALUES ($1, $2, 1, $3, $4::"ReportChromeType", 'PUBLISHED', $5,
                       $6, $7, $8, $9, $10::jsonb, $11, $12, now())
               ON CONFLICT (code, version) DO UPDATE SET
                 name = EXCLUDED.name,
                 engine_version = EXCLUDED.engine_version,
                 spec_schema_version = EXCLUDED.spec_schema_version,
                 authoring_transcript_version = EXCLUDED.authoring_transcript_version,
                 supported_locales = EXCLUDED.supported_locales,
                 spec_json = EXCLUDED.spec_json,
                 spec_sha256 = EXCLUDED.spec_sha256,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(code)
        .bind(name)
        .bind(chrome_type)
        .bind(!other_default)
        .bind(ENGINE_VERSION)
        .bind(SPEC_VERSION)
        .bind(TRANSCRIPT_VERSION)
        .bind(&snapshot.supported_locales)
        .bind(spec_json)
        .bind(&snapshot.spec_sha256)
        .bind(created_by_user_id)
        .execute(&mut *transaction)
        .await?;
    }

    transaction.commit().await?;
    Ok(snapshots.len() as u64)
}

/// A default revoked by [`reconcile_chrome_defaults`] (`RevokedChromeDefault`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokedChromeDefault {
    pub subject: ChromeDefaultSubject,
    pub id: Uuid,
    pub code: String,
    pub merchant_id: Option<Uuid>,
    pub reason: String,
}

/// `subject: "PLATFORM" | "MERCHANT"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeDefaultSubject {
    Platform,
    Merchant,
}

impl ChromeDefaultSubject {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Platform => "PLATFORM",
            Self::Merchant => "MERCHANT",
        }
    }
}

/// Compatibility status of a stored chrome spec (`COMPATIBLE` / `NEEDS_MIGRATION` / `INVALID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeCompatibility {
    Compatible,
    NeedsMigration,
    Invalid,
}

impl ChromeCompatibility {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compatible => "COMPATIBLE",
            Self::NeedsMigration => "NEEDS_MIGRATION",
            Self::Invalid => "INVALID",
        }
    }
}

/// The classification result needed by reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeClassification {
    pub status: ChromeCompatibility,
    pub reason_code: Option<&'static str>,
}

impl ChromeClassification {
    /// `compatibility.reasonCode ?? compatibility.status`.
    #[must_use]
    pub fn reason(&self) -> &'static str {
        self.reason_code.unwrap_or_else(|| self.status.as_str())
    }
}

fn is_object(value: &Value) -> bool {
    value.is_object()
}

fn kebab_code(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 3 || bytes.len() > 64 {
        return false;
    }
    if value.starts_with('-') || value.ends_with('-') {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && !value.contains("--")
}

fn js_len(value: &str) -> usize {
    // Every bound the schema expresses in code points is ASCII in practice; counting chars is the
    // closest JS `.length` equivalent for the allowed content (`j`/emoji are not used).
    value.chars().count()
}

fn number_in(value: &Value, path: &[&str], min: f64, max: f64) -> bool {
    let mut current = value;
    for key in path {
        match current.get(*key) {
            Some(next) => current = next,
            None => return true, // optional or defaulted by zod
        }
    }
    current
        .as_f64()
        .is_some_and(|number| number >= min && number <= max)
}

/// A structural subset of `ReportChromeSpecSchema` (`lib/reportEngineSdk/types/chromeSpec.ts`).
///
/// This is the schema gate reconciliation uses: it accepts every spec the released schema accepts
/// for the fields the renderer needs and rejects the shapes that made a stored chrome unusable
/// (wrong kind, missing template/i18n, bad enums, out-of-range geometry). Zod refinements that need
/// the full renderer (variable allow-list completeness) are checked when a chrome is executed.
#[must_use]
pub fn valid_chrome_schema(spec: &Value) -> bool {
    if !is_object(spec) {
        return false;
    }
    if spec.get("spec_kind").and_then(Value::as_str) != Some("REPORT_CHROME") {
        return false;
    }
    if spec.get("spec_version").and_then(Value::as_str) != Some(SPEC_VERSION) {
        return false;
    }
    let Some(chrome) = spec.get("chrome").filter(|value| value.is_object()) else {
        return false;
    };
    let Some(code) = chrome.get("code").and_then(Value::as_str) else {
        return false;
    };
    if !kebab_code(code) {
        return false;
    }
    let Some(name) = chrome.get("name").and_then(Value::as_str) else {
        return false;
    };
    if !(3..=120).contains(&js_len(name)) {
        return false;
    }
    if !matches!(
        chrome.get("chrome_type").and_then(Value::as_str),
        Some("HEADER" | "FOOTER")
    ) {
        return false;
    }
    if let Some(description) = chrome.get("description") {
        match description.as_str() {
            Some(text) if js_len(text) <= 500 => {}
            _ => return false,
        }
    }
    if !number_in(spec, &["chrome", "height_mm"], 8.0, 45.0) {
        return false;
    }
    if chrome
        .get("show_on_first_page")
        .is_some_and(|show| !show.is_boolean())
    {
        return false;
    }
    if chrome.get("border_style").is_some_and(|style| {
        !matches!(
            style.as_str(),
            Some("NONE" | "THIN_RULE" | "DOUBLE_BANK_RULE" | "ACCENT_BAND")
        )
    }) {
        return false;
    }
    if let Some(band) = chrome.get("accent_band") {
        if !is_object(band) {
            return false;
        }
        if band
            .get("position")
            .is_some_and(|position| !matches!(position.as_str(), Some("TOP" | "BOTTOM")))
        {
            return false;
        }
        if !number_in(spec, &["chrome", "accent_band", "height_mm"], 0.5, 6.0) {
            return false;
        }
        if !number_in(spec, &["chrome", "accent_band", "radius_mm"], 0.0, 3.0) {
            return false;
        }
        let Some(segments) = band.get("segments").and_then(Value::as_array) else {
            return false;
        };
        if !(2..=6).contains(&segments.len()) {
            return false;
        }
        for segment in segments {
            let Some(color) = segment.get("color").and_then(Value::as_str) else {
                return false;
            };
            if !(color.len() == 7
                && color.starts_with('#')
                && color[1..].chars().all(|c| c.is_ascii_hexdigit()))
            {
                return false;
            }
            if !segment
                .get("width_percent")
                .and_then(Value::as_f64)
                .is_some_and(|width| (1.0..=100.0).contains(&width))
            {
                return false;
            }
        }
    }

    // `required_assets` has a zod default: an omitted field is valid and means [].
    if let Some(value) = spec.get("required_assets") {
        let Some(assets) = value.as_array() else {
            return false;
        };
        if assets.len() > 10 {
            return false;
        }
        for asset in assets {
            let Some(key) = asset.get("asset_key").and_then(Value::as_str) else {
                return false;
            };
            if key.is_empty()
                || !key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return false;
            }
            let Some(file) = asset.get("file_name").and_then(Value::as_str) else {
                return false;
            };
            if file.is_empty()
                || !file
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            {
                return false;
            }
            if !matches!(
                asset.get("mime_type").and_then(Value::as_str),
                Some("image/png" | "image/jpeg" | "image/webp" | "image/svg+xml")
            ) {
                return false;
            }
            if asset.get("alt_i18n_key").and_then(Value::as_str).is_none() {
                return false;
            }
            if asset.get("max_width_mm").is_some()
                && !number_in(asset, &["max_width_mm"], 2.0, 180.0)
            {
                return false;
            }
            if asset.get("max_height_mm").is_some()
                && !number_in(asset, &["max_height_mm"], 2.0, 40.0)
            {
                return false;
            }
        }
    }

    finish_chrome_validation(spec)
}

/// The `ChromeVariableBindingSchema` allow-list.
const CHROME_VARIABLES: [&str; 20] = [
    "institutionName",
    "reportTitle",
    "reportSubtitle",
    "reportCode",
    "reportVersion",
    "generatedAtIso",
    "generatedAtFormatted",
    "actorName",
    "actorEmail",
    "actorRole",
    "selectedLocale",
    "merchantTradeName",
    "merchantLegalName",
    "merchantDisplayName",
    "periodSummary",
    "defaultCurrency",
    "classificationBadge",
    "verificationHashShort",
    "pageNumber",
    "totalPages",
];

fn finish_chrome_validation(spec: &Value) -> bool {
    let Some(i18n) = spec.get("i18n").filter(|value| value.is_object()) else {
        return false;
    };
    if i18n
        .get("default_locale")
        .is_some_and(|locale| !locale.is_string())
    {
        return false;
    }
    let Some(locales) = i18n.get("locales").and_then(Value::as_object) else {
        return false;
    };
    if !(locales.contains_key("en") && locales.contains_key("ar")) {
        return false;
    }
    if !locales.values().all(|dictionary| {
        dictionary
            .as_object()
            .is_some_and(|entries| entries.values().all(Value::is_string))
    }) {
        return false;
    }
    let Some(template) = spec.get("template").filter(|value| value.is_object()) else {
        return false;
    };
    let Some(html) = template.get("html").and_then(Value::as_str) else {
        return false;
    };
    if html.is_empty() || js_len(html) > 20_000 {
        return false;
    }
    if let Some(css) = template.get("scoped_css") {
        match css.as_str() {
            Some(text) if js_len(text) <= 15_000 => {}
            _ => return false,
        }
    }
    if let Some(variables) = template.get("used_variables") {
        let Some(values) = variables.as_array() else {
            return false;
        };
        if !values.iter().all(|value| {
            value
                .as_str()
                .is_some_and(|name| CHROME_VARIABLES.contains(&name))
        }) {
            return false;
        }
    }
    true
}

/// `classifyStoredChromeSpec` for the reconciliation gate.
///
/// `stored_engine_version`/`stored_spec_version` are the row columns; a stored spec version of
/// `None` falls back to the declared `spec_version` as TS does.
#[must_use]
pub fn classify_stored_chrome_spec(
    spec_json: &Value,
    stored_engine_version: Option<&str>,
    stored_spec_version: Option<&str>,
) -> ChromeClassification {
    let declared = spec_json.get("spec_version").and_then(Value::as_str);
    let kind = spec_json.get("spec_kind").and_then(Value::as_str);
    let stored_spec = stored_spec_version.or(declared);

    if kind != Some("REPORT_CHROME") {
        return ChromeClassification {
            status: ChromeCompatibility::Invalid,
            reason_code: Some("WRONG_SPEC_KIND"),
        };
    }
    let Some(engine) = stored_engine_version.filter(|value| !value.is_empty()) else {
        return ChromeClassification {
            status: ChromeCompatibility::NeedsMigration,
            reason_code: Some("MISSING_VERSION_METADATA"),
        };
    };
    let Some(spec_version) = stored_spec.filter(|value| !value.is_empty()) else {
        return ChromeClassification {
            status: ChromeCompatibility::NeedsMigration,
            reason_code: Some("MISSING_VERSION_METADATA"),
        };
    };
    if !pg_report_engine::version::is_supported_engine_version(Some(engine)) {
        return ChromeClassification {
            status: ChromeCompatibility::NeedsMigration,
            reason_code: Some("ENGINE_MAJOR_VERSION_MISMATCH"),
        };
    }
    if !pg_report_engine::version::is_supported_chrome_spec_version(Some(spec_version)) {
        return ChromeClassification {
            status: ChromeCompatibility::NeedsMigration,
            reason_code: Some("SPEC_VERSION_UNSUPPORTED"),
        };
    }
    if !valid_chrome_schema(spec_json) {
        return ChromeClassification {
            status: ChromeCompatibility::Invalid,
            reason_code: Some("CURRENT_SCHEMA_VALIDATION_FAILED"),
        };
    }
    ChromeClassification {
        status: ChromeCompatibility::Compatible,
        reason_code: None,
    }
}

/// Revokes every global chrome default this engine cannot run.
///
/// Mirrors `reconcileReportChromeDefaults()`: platform defaults first, then merchant defaults; only
/// incompatible rows are updated (`is_default_global = false`, revocation time and reason). The
/// caller logs the returned count; this function never prints.
///
/// # Errors
/// Returns a [`SeedError`] on a database error.
pub async fn reconcile_chrome_defaults(
    pool: &PgPool,
) -> Result<Vec<RevokedChromeDefault>, SeedError> {
    let now: DateTime<Utc> = Utc::now();
    let mut revoked = Vec::new();
    let mut transaction = pool.begin().await?;

    let platform_rows = sqlx::query(
        "SELECT id, code, engine_version, spec_schema_version, spec_json \
         FROM report_chrome_specs WHERE is_default_global = true",
    )
    .fetch_all(&mut *transaction)
    .await?;
    for row in platform_rows {
        let id: Uuid = row.try_get("id")?;
        let code: String = row.try_get("code")?;
        let engine_version: String = row.try_get("engine_version")?;
        let spec_version: String = row.try_get("spec_schema_version")?;
        let spec_json: Value = row.try_get("spec_json")?;
        let classification = classify_stored_chrome_spec(
            &spec_json,
            Some(engine_version.as_str()),
            Some(spec_version.as_str()),
        );
        if classification.status == ChromeCompatibility::Compatible {
            continue;
        }
        sqlx::query(
            "UPDATE report_chrome_specs \
             SET is_default_global = false, default_revoked_at = $2, \
                 default_revoked_reason = $3, updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(classification.reason())
        .execute(&mut *transaction)
        .await?;
        revoked.push(RevokedChromeDefault {
            subject: ChromeDefaultSubject::Platform,
            id,
            code,
            merchant_id: None,
            reason: classification.reason().to_owned(),
        });
    }

    let merchant_rows = sqlx::query(
        "SELECT id, merchant_id, code, engine_version, spec_schema_version, spec_json \
         FROM merchant_report_chrome_specs WHERE is_default_for_merchant = true",
    )
    .fetch_all(&mut *transaction)
    .await?;
    for row in merchant_rows {
        let id: Uuid = row.try_get("id")?;
        let merchant_id: Uuid = row.try_get("merchant_id")?;
        let code: String = row.try_get("code")?;
        let engine_version: String = row.try_get("engine_version")?;
        let spec_version: String = row.try_get("spec_schema_version")?;
        let spec_json: Value = row.try_get("spec_json")?;
        let classification = classify_stored_chrome_spec(
            &spec_json,
            Some(engine_version.as_str()),
            Some(spec_version.as_str()),
        );
        if classification.status == ChromeCompatibility::Compatible {
            continue;
        }
        sqlx::query(
            "UPDATE merchant_report_chrome_specs \
             SET is_default_for_merchant = false, default_revoked_at = $2, \
                 default_revoked_reason = $3, updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(classification.reason())
        .execute(&mut *transaction)
        .await?;
        revoked.push(RevokedChromeDefault {
            subject: ChromeDefaultSubject::Merchant,
            id,
            code,
            merchant_id: Some(merchant_id),
            reason: classification.reason().to_owned(),
        });
    }

    transaction.commit().await?;
    Ok(revoked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_released_chrome_specs_are_compatible() {
        for snapshot in defaults().expect("snapshots") {
            let classification = classify_stored_chrome_spec(
                &snapshot.spec,
                Some(ENGINE_VERSION),
                Some(SPEC_VERSION),
            );
            assert_eq!(
                classification.status,
                ChromeCompatibility::Compatible,
                "{}",
                chrome_code(&snapshot).expect("code")
            );
            assert_eq!(chrome_type(&snapshot).expect("type"), {
                if snapshot.spec["chrome"]["chrome_type"] == "HEADER" {
                    "HEADER"
                } else {
                    "FOOTER"
                }
            });
        }
    }

    #[test]
    fn wrong_kind_and_missing_metadata_are_classified_like_typescript() {
        let wrong = serde_json::json!({ "spec_kind": "REPORT_SPEC" });
        assert_eq!(
            classify_stored_chrome_spec(&wrong, Some(ENGINE_VERSION), Some(SPEC_VERSION)).reason(),
            "WRONG_SPEC_KIND"
        );

        let header = defaults().expect("snapshots").remove(0);
        assert_eq!(
            classify_stored_chrome_spec(&header.spec, None, None).reason(),
            "MISSING_VERSION_METADATA"
        );
        assert_eq!(
            classify_stored_chrome_spec(&header.spec, Some("2.0.0"), Some(SPEC_VERSION)).reason(),
            "ENGINE_MAJOR_VERSION_MISMATCH"
        );
        assert_eq!(
            classify_stored_chrome_spec(&header.spec, Some(ENGINE_VERSION), Some("2.0")).reason(),
            "SPEC_VERSION_UNSUPPORTED"
        );
        assert_eq!(
            classify_stored_chrome_spec(
                &serde_json::json!({
                    "spec_kind": "REPORT_CHROME",
                    "spec_version": "1.0",
                    "chrome": { "code": "Bad Code", "name": "x", "chrome_type": "HEADER" }
                }),
                Some(ENGINE_VERSION),
                Some(SPEC_VERSION)
            )
            .reason(),
            "CURRENT_SCHEMA_VALIDATION_FAILED"
        );
    }

    #[test]
    fn the_structural_schema_rejects_broken_geometry_and_i18n() {
        let mut header = defaults().expect("snapshots").remove(0).spec;
        assert!(valid_chrome_schema(&header));

        // `required_assets` and `scoped_css` have zod defaults: an omitted field is valid.
        header
            .as_object_mut()
            .expect("spec")
            .remove("required_assets");
        assert!(valid_chrome_schema(&header));

        header["chrome"]["height_mm"] = serde_json::json!(60);
        assert!(!valid_chrome_schema(&header));
        header["chrome"]["height_mm"] = serde_json::json!(22);

        header["template"]["used_variables"] = serde_json::json!(["notAVariable"]);
        assert!(!valid_chrome_schema(&header));
        header["template"]["used_variables"] = serde_json::json!(["pageNumber", "totalPages"]);
        assert!(valid_chrome_schema(&header));

        header["i18n"]["locales"]
            .as_object_mut()
            .expect("locales")
            .remove("ar");
        assert!(!valid_chrome_schema(&header));
    }
}
