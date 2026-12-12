//! Host catalogue and engine limits for the Report Studio.
//!
//! The SDK is host-agnostic; `pg-report-engine` already owns the catalog types and the verifier,
//! but a host must supply its institution metadata, role/authority catalogues, global limits and
//! the schema snapshot. This module is the payment-gateway host contract (a port of
//! `core-back/engine/reportStudio/paymentGatewayHostConfig.ts` and the reference-data subset of
//! `merchantHostConfig.ts`) plus the two pure helpers the routes share: the merchant-safe spec
//! projection and the AI repair prompt.
//!
//! The schema snapshot itself is generated from `buildSchemaCatalog()` (123 models / 131 enums as
//! of engine 1.0.0) and committed under `bins/core-rs`; [`HostSnapshot::parse`] reads it into the
//! typed [`Catalog`] so the compiler and the verifier run against exactly the TS catalogue.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::authority::{
    Catalog, CatalogColumn, CatalogKeyPair, CatalogModel, CatalogRelation, ConflictRule, Domain,
    MerchantScopable, Sensitivity,
};
use crate::diagnostics::{ReportDiagnostic, Severity};
use crate::version::{REPORT_CHROME_SPEC_VERSION, REPORT_ENGINE_VERSION, REPORT_SPEC_VERSION};

/// `host.globalLimits` (staff line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalLimits {
    /// `maxDatasetsPerReport`.
    pub max_datasets_per_report: u32,
    /// `maxJoinsPerDataset`.
    pub max_joins_per_dataset: u32,
    /// `maxRowsPerDataset`.
    pub max_rows_per_dataset: u32,
    /// `maxQueryTimeoutMs`.
    pub max_query_timeout_ms: u32,
    /// `maxExplainCost`.
    pub max_explain_cost: u64,
    /// `maxSeqScanCost`.
    pub max_seq_scan_cost: u64,
    /// `maxAssetZipBytes` (15 MiB).
    pub max_asset_zip_bytes: u64,
    /// `maxSingleAssetBytes` (5 MiB).
    pub max_single_asset_bytes: u64,
}

impl Default for GlobalLimits {
    fn default() -> Self {
        Self {
            max_datasets_per_report: 64,
            max_joins_per_dataset: 6,
            max_rows_per_dataset: 10_000,
            max_query_timeout_ms: 15_000,
            max_explain_cost: 150_000,
            max_seq_scan_cost: 25_000,
            max_asset_zip_bytes: 15 * 1024 * 1024,
            max_single_asset_bytes: 5 * 1024 * 1024,
        }
    }
}

/// The merchant line's `globalLimits` (`merchantHostConfig.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MerchantLimits {
    /// `maxDatasetsPerReport` (6).
    pub max_datasets_per_report: u32,
    /// `maxJoinsPerDataset` (2).
    pub max_joins_per_dataset: u32,
    /// `maxRowsPerDataset`.
    pub max_rows_per_dataset: u32,
    /// `maxQueryTimeoutMs` (5 s).
    pub max_query_timeout_ms: u32,
    /// `maxAssetZipBytes` (2 MiB).
    pub max_asset_zip_bytes: u64,
    /// `maxSingleAssetBytes` (1 MiB).
    pub max_single_asset_bytes: u64,
}

impl Default for MerchantLimits {
    fn default() -> Self {
        Self {
            max_datasets_per_report: 6,
            max_joins_per_dataset: 2,
            max_rows_per_dataset: 10_000,
            max_query_timeout_ms: 5_000,
            max_asset_zip_bytes: 2 * 1024 * 1024,
            max_single_asset_bytes: 1024 * 1024,
        }
    }
}

/// The payment-gateway host configuration (minus the ports and autocomplete providers).
#[derive(Debug, Clone, PartialEq)]
pub struct ReportHost {
    /// `institutionName`.
    pub institution_name: String,
    /// `defaultCurrency`.
    pub default_currency: String,
    /// `defaultTimezone`.
    pub default_timezone: String,
    /// `supportedLocales`.
    pub supported_locales: Vec<String>,
    /// `mandatoryDefaultLocales`.
    pub mandatory_default_locales: Vec<String>,
    /// `rolesCatalog`.
    pub roles: Vec<String>,
    /// `authoritiesCatalog`.
    pub authorities: Vec<String>,
    /// `securityOverrideAuthority`.
    pub security_override_authority: String,
    /// `securityOverrideRoles`.
    pub security_override_roles: Vec<String>,
    /// `piiUnmaskAuthorities`.
    pub pii_unmask_authorities: Vec<String>,
    /// `defaultCurrencyMinorUnitScale`.
    pub default_currency_minor_unit_scale: u32,
    /// `globalLimits`.
    pub limits: GlobalLimits,
}

impl Default for ReportHost {
    fn default() -> Self {
        Self {
            institution_name: "Libyan National Payment Gateway".to_owned(),
            default_currency: "LYD".to_owned(),
            default_timezone: "Africa/Tripoli".to_owned(),
            supported_locales: ["en", "ar", "fr", "it", "tr"]
                .iter()
                .map(|locale| (*locale).to_owned())
                .collect(),
            mandatory_default_locales: vec!["en".to_owned(), "ar".to_owned()],
            roles: STAFF_ROLES.iter().map(|role| (*role).to_owned()).collect(),
            authorities: STAFF_AUTHORITIES
                .iter()
                .map(|authority| (*authority).to_owned())
                .collect(),
            security_override_authority: "security:write".to_owned(),
            security_override_roles: vec!["SECURITY_ADMIN".to_owned()],
            pii_unmask_authorities: vec!["security:write".to_owned()],
            default_currency_minor_unit_scale: 1000,
            limits: GlobalLimits::default(),
        }
    }
}

impl ReportHost {
    /// The merchant-reporting host view (only the merchant-safe catalogue and its limits differ).
    #[must_use]
    pub fn merchant_view(&self) -> Self {
        Self {
            supported_locales: vec!["en".to_owned(), "ar".to_owned()],
            mandatory_default_locales: vec!["en".to_owned(), "ar".to_owned()],
            roles: vec!["MERCHANT_ADMIN".to_owned(), "MERCHANT_STAFF".to_owned()],
            authorities: vec![
                "report_engine:run".to_owned(),
                "report_engine:author".to_owned(),
            ],
            security_override_authority: "report_engine:author".to_owned(),
            security_override_roles: Vec::new(),
            pii_unmask_authorities: Vec::new(),
            limits: GlobalLimits {
                max_datasets_per_report: 6,
                max_joins_per_dataset: 2,
                max_rows_per_dataset: 10_000,
                max_query_timeout_ms: 5_000,
                max_explain_cost: 60_000,
                max_seq_scan_cost: 1,
                max_asset_zip_bytes: 2 * 1024 * 1024,
                max_single_asset_bytes: 1024 * 1024,
            },
            ..self.clone()
        }
    }
}

/// `host.rolesCatalog`.
pub const STAFF_ROLES: [&str; 7] = [
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "OPERATOR",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
];

/// `host.authoritiesCatalog`.
pub const STAFF_AUTHORITIES: [&str; 21] = [
    "merchant:read",
    "merchant:write",
    "kyb:read",
    "compliance:read",
    "compliance:write",
    "aml:read",
    "aml:write",
    "report:review",
    "report:approve",
    "finance:read",
    "finance:write",
    "cashout:read",
    "commission:read",
    "velocity:read",
    "reconciliation:read",
    "gateway:read",
    "operator:read",
    "security:read",
    "security:write",
    "report_engine:author",
    "report_engine:run",
];

/// A parsed host snapshot: the published configuration plus the typed schema catalogue.
#[derive(Debug, Clone, PartialEq)]
pub struct HostSnapshot {
    /// Host metadata and limits.
    pub host: ReportHost,
    /// Models, relations, enums and conflict rules.
    pub catalog: Catalog,
}

impl HostSnapshot {
    /// Parses the committed JSON snapshot.
    ///
    /// The accepted keys are the TS host config (`institutionName`, `defaultCurrency`,
    /// `defaultTimezone`, `models`, `enums`, `authorityConflictMatrix`) and the Rust catalog
    /// spelling (`conflict_rules`). Unknown keys are ignored so the snapshot can carry transcript
    /// metadata too.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let value: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
        let mut host = ReportHost::default();
        if let Some(name) = value.get("institutionName").and_then(Value::as_str) {
            host.institution_name = name.to_owned();
        }
        if let Some(currency) = value.get("defaultCurrency").and_then(Value::as_str) {
            host.default_currency = currency.to_owned();
        }
        if let Some(timezone) = value.get("defaultTimezone").and_then(Value::as_str) {
            host.default_timezone = timezone.to_owned();
        }
        if let Some(locales) = value.get("supportedLocales").and_then(Value::as_array) {
            let parsed: Vec<String> = locales
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            if !parsed.is_empty() {
                host.supported_locales = parsed;
            }
        }
        let mut catalog = Catalog::new();
        if let Some(models) = value.get("models") {
            for (key, model) in model_entries(models) {
                if let Some(parsed) = parse_model(&key, &model) {
                    catalog.models.insert(parsed.model_name.clone(), parsed);
                }
            }
        }
        if let Some(enums) = value.get("enums").and_then(Value::as_object) {
            for (name, values) in enums {
                let values: Vec<String> = values
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                catalog.enums.insert(name.clone(), values);
            }
        }
        let conflict_values = value
            .get("conflict_rules")
            .or_else(|| value.get("authorityConflictMatrix"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for rule in conflict_values {
            if let Some(parsed) = parse_conflict_rule(&rule) {
                catalog.conflict_rules.push(parsed);
            }
        }
        host.roles = STAFF_ROLES.iter().map(|role| (*role).to_owned()).collect();
        host.authorities = STAFF_AUTHORITIES
            .iter()
            .map(|authority| (*authority).to_owned())
            .collect();
        catalog.roles = host.roles.clone();
        catalog.authorities = host.authorities.clone();
        Self { host, catalog }
    }

    /// The staff execution host (`ReportExecutor`).
    #[must_use]
    pub fn execution_host(&self) -> crate::executor::ExecutionHost {
        crate::executor::ExecutionHost::new(
            self.host.institution_name.clone(),
            self.host.default_currency.clone(),
        )
        .with_max_query_timeout_ms(self.host.limits.max_query_timeout_ms)
        .with_max_rows_per_dataset(self.host.limits.max_rows_per_dataset)
        .with_minor_unit_scale(self.host.default_currency_minor_unit_scale)
        .with_pii_unmask_authorities(self.host.pii_unmask_authorities.clone())
    }
}

fn model_entries(models: &Value) -> Vec<(String, Value)> {
    match models {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let key = value
                    .get("model_name")
                    .or_else(|| value.get("modelName"))
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("model{index}"), str::to_owned);
                (key, value.clone())
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn pick<'a>(value: &'a Value, snake: &str, camel: &str) -> Option<&'a Value> {
    value.get(snake).or_else(|| value.get(camel))
}

fn parse_model(key: &str, model: &Value) -> Option<CatalogModel> {
    let model_name = pick(model, "model_name", "modelName")
        .and_then(Value::as_str)
        .unwrap_or(key)
        .to_owned();
    let table_name = pick(model, "table_name", "tableName")
        .and_then(Value::as_str)
        .unwrap_or(model_name.as_str())
        .to_owned();
    let domain = pick(model, "domain", "domain")
        .and_then(Value::as_str)
        .and_then(parse_domain)
        .unwrap_or(Domain::Operations);
    let mut columns = BTreeMap::new();
    if let Some(entries) = pick(model, "columns", "columns") {
        for (name, column) in model_entries(entries) {
            if let Some(parsed) = parse_column(&name, &column) {
                columns.insert(parsed.name.clone(), parsed);
            }
        }
    }
    let mut relations = BTreeMap::new();
    if let Some(entries) = pick(model, "relations", "relations") {
        for (name, relation) in model_entries(entries) {
            if let Some(parsed) = parse_relation(&name, &relation) {
                relations.insert(parsed.name.clone(), parsed);
            }
        }
    }
    let strings = |key: &str, camel: &str| -> Vec<String> {
        pick(model, key, camel)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let merchant_scopable =
        pick(model, "merchant_scopable", "merchantScopable").and_then(|value| {
            Some(MerchantScopable {
                merchant_id_column: pick(value, "merchant_id_column", "merchantIdColumn")?
                    .as_str()?
                    .to_owned(),
                application_id_column: pick(value, "application_id_column", "applicationIdColumn")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        });
    Some(CatalogModel {
        model_name,
        table_name,
        domain,
        columns,
        required_authorities: strings("required_authorities", "requiredAuthorities"),
        natural_roles: strings("natural_roles", "naturalRoles"),
        confidential_aml_only: pick(model, "confidential_aml_only", "confidentialAmlOnly")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        merchant_scopable,
        relations,
        max_rows_returned: pick(model, "max_rows_returned", "maxRowsReturned")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
    })
}

fn parse_column(name: &str, column: &Value) -> Option<CatalogColumn> {
    let sensitivity = pick(column, "sensitivity", "sensitivity")
        .and_then(Value::as_str)
        .map(parse_sensitivity)
        .unwrap_or(Sensitivity::Internal);
    Some(CatalogColumn {
        name: pick(column, "name", "name")
            .and_then(Value::as_str)
            .unwrap_or(name)
            .to_owned(),
        sensitivity,
        redaction_strategy: pick(column, "redaction_strategy", "redactionStrategy")
            .and_then(Value::as_str)
            .map(str::to_owned),
        db_column_name: pick(column, "db_column_name", "dbColumnName")
            .and_then(Value::as_str)
            .map(str::to_owned),
        column_type: pick(column, "column_type", "type")
            .and_then(Value::as_str)
            .map(str::to_owned),
        enum_name: pick(column, "enum_name", "enumName")
            .and_then(Value::as_str)
            .map(str::to_owned),
        minor_unit_scale: pick(column, "minor_unit_scale", "minorUnitScale")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
    })
}

fn parse_relation(name: &str, relation: &Value) -> Option<CatalogRelation> {
    let key_pairs = pick(relation, "key_pairs", "keyPairs")
        .and_then(Value::as_array)
        .map(|pairs| {
            pairs
                .iter()
                .filter_map(|pair| {
                    Some(CatalogKeyPair {
                        source_key: pick(pair, "source_key", "sourceKey")?.as_str()?.to_owned(),
                        target_key: pick(pair, "target_key", "targetKey")?.as_str()?.to_owned(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(CatalogRelation {
        name: pick(relation, "name", "name")
            .and_then(Value::as_str)
            .unwrap_or(name)
            .to_owned(),
        target_model: pick(relation, "target_model", "targetModel")?
            .as_str()?
            .to_owned(),
        cardinality: pick(relation, "cardinality", "cardinality")
            .and_then(Value::as_str)
            .map(str::to_owned),
        source_key: pick(relation, "source_key", "sourceKey")
            .and_then(Value::as_str)
            .map(str::to_owned),
        target_key: pick(relation, "target_key", "targetKey")
            .and_then(Value::as_str)
            .map(str::to_owned),
        key_pairs,
    })
}

fn parse_conflict_rule(rule: &Value) -> Option<ConflictRule> {
    Some(ConflictRule {
        domain_a: pick(rule, "domain_a", "domainA")
            .and_then(Value::as_str)
            .and_then(parse_domain)?,
        domain_b: pick(rule, "domain_b", "domainB")
            .and_then(Value::as_str)
            .and_then(parse_domain)?,
        conflict_code: pick(rule, "conflict_code", "conflictCode")?
            .as_str()?
            .to_owned(),
        description: rule.get("description")?.as_str()?.to_owned(),
        resolution_hint: pick(rule, "resolution_hint", "resolutionHint")?
            .as_str()?
            .to_owned(),
    })
}

/// `CatalogDomain` from its wire label.
#[must_use]
pub fn parse_domain(raw: &str) -> Option<Domain> {
    match raw {
        "LEDGER" => Some(Domain::Ledger),
        "PAYMENTS" => Some(Domain::Payments),
        "MERCHANTS" => Some(Domain::Merchants),
        "COMPLIANCE_AML" => Some(Domain::ComplianceAml),
        "GATEWAYS" => Some(Domain::Gateways),
        "RECONCILIATION" => Some(Domain::Reconciliation),
        "SECURITY_AUDIT" => Some(Domain::SecurityAudit),
        "OPERATIONS" => Some(Domain::Operations),
        _ => None,
    }
}

/// `ColumnSensitivity` from its wire label.
#[must_use]
pub fn parse_sensitivity(raw: &str) -> Sensitivity {
    match raw {
        "PUBLIC" => Sensitivity::Public,
        "CONFIDENTIAL_AML" => Sensitivity::ConfidentialAml,
        "PII_MASKED" => Sensitivity::PiiMasked,
        "FORBIDDEN_SECRET" => Sensitivity::ForbiddenSecret,
        _ => Sensitivity::Internal,
    }
}

/// The stored spec shape returned to merchants: no `datasets[].from_model/joins/where` query AST and no
/// `suggested_access` (a merchant must not see the staff authority inference).
#[must_use]
pub fn merchant_safe_spec(spec: &Value) -> Value {
    let Some(root) = spec.as_object() else {
        return spec.clone();
    };
    let mut output = Map::new();
    for (key, value) in root {
        if key == "suggested_access" || key == "datasets" {
            continue;
        }
        output.insert(key.clone(), value.clone());
    }
    let datasets = root
        .get("datasets")
        .and_then(Value::as_array)
        .map(|datasets| {
            datasets
                .iter()
                .map(|dataset| {
                    let select = dataset
                        .get("select")
                        .and_then(Value::as_array)
                        .map(|fields| {
                            fields
                                .iter()
                                .map(|field| {
                                    let mut output = Map::new();
                                    if let Some(alias) = field.get("alias") {
                                        output.insert("alias".to_owned(), alias.clone());
                                    }
                                    if let Some(hint) = field.get("format_hint") {
                                        output.insert("format_hint".to_owned(), hint.clone());
                                    }
                                    if let Some(key) =
                                        field.get("label_i18n_key").and_then(Value::as_str)
                                    {
                                        output.insert(
                                            "label_i18n_key".to_owned(),
                                            Value::String(key.to_owned()),
                                        );
                                    }
                                    Value::Object(output)
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let window_fields = dataset
                        .get("window_fields")
                        .and_then(Value::as_array)
                        .map(|fields| {
                            fields
                                .iter()
                                .map(|field| {
                                    let mut output = Map::new();
                                    if let Some(alias) = field.get("alias") {
                                        output.insert("alias".to_owned(), alias.clone());
                                    }
                                    if let Some(hint) = field.get("format_hint") {
                                        output.insert("format_hint".to_owned(), hint.clone());
                                    }
                                    if let Some(key) = field.get("label_i18n_key") {
                                        output.insert("label_i18n_key".to_owned(), key.clone());
                                    }
                                    Value::Object(output)
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let mut output = Map::new();
                    if let Some(id) = dataset.get("dataset_id") {
                        output.insert("dataset_id".to_owned(), id.clone());
                    }
                    output.insert("select".to_owned(), Value::Array(select));
                    output.insert("window_fields".to_owned(), Value::Array(window_fields));
                    Value::Object(output)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    output.insert("datasets".to_owned(), Value::Array(datasets));
    Value::Object(output)
}

/// `buildReportRepairPrompt` (byte-identical line structure).
#[must_use]
pub fn build_report_repair_prompt(raw_spec_json: &str, diagnostics: &[ReportDiagnostic]) -> String {
    let errors: Vec<&ReportDiagnostic> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .collect();
    let warnings: Vec<&ReportDiagnostic> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Warning)
        .collect();
    let mut lines: Vec<String> = vec![
        "The Report Descriptor Spec you generated failed verification in the Report Engine Studio."
            .to_owned(),
        "Fix every error below using only the authoring transcript. Return the complete corrected JSON spec (one object, no commentary)."
            .to_owned(),
        String::new(),
        format!("### Verification Errors ({})", errors.len()),
    ];
    for (index, diagnostic) in errors.iter().enumerate() {
        let mut line = format!(
            "{}. **[Layer {} — {}]** at `{}`: {}",
            index + 1,
            diagnostic.layer,
            diagnostic.code,
            diagnostic.path,
            diagnostic.message
        );
        if let Some(hint) = diagnostic.hint.as_deref() {
            line.push_str(&format!("\n   - **How to fix:** {hint}"));
        }
        lines.push(line);
    }
    if !warnings.is_empty() {
        lines.push(String::new());
        lines.push(format!("### Warnings ({})", warnings.len()));
        for (index, diagnostic) in warnings.iter().enumerate() {
            let mut line = format!(
                "{}. **[Layer {} — {}]** at `{}`: {}",
                index + 1,
                diagnostic.layer,
                diagnostic.code,
                diagnostic.path,
                diagnostic.message
            );
            if let Some(hint) = diagnostic.hint.as_deref() {
                line.push_str(&format!("\n   - **Recommendation:** {hint}"));
            }
            lines.push(line);
        }
    }
    lines.push(String::new());
    lines.push(
        "Before returning, re-run the transcript self-validation checklist (section 1.2) and confirm every item passes."
            .to_owned(),
    );
    lines.push(String::new());
    lines.push("### Original Spec Submitted".to_owned());
    lines.push("```json".to_owned());
    lines.push(raw_spec_json.to_owned());
    lines.push("```".to_owned());
    lines.join("\n")
}

/// The contract versions a saved spec/transcript is stamped with.
#[must_use]
pub fn contract_versions() -> (Value, &'static str, &'static str, &'static str) {
    (
        serde_json::json!({
            "engineVersion": REPORT_ENGINE_VERSION,
            "specVersion": REPORT_SPEC_VERSION,
            "chromeSpecVersion": REPORT_CHROME_SPEC_VERSION,
        }),
        REPORT_ENGINE_VERSION,
        REPORT_SPEC_VERSION,
        REPORT_CHROME_SPEC_VERSION,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_snapshot_parses_snake_and_camel_models() {
        let snapshot = json!({
            "institutionName": "Bank",
            "defaultCurrency": "LYD",
            "defaultTimezone": "Africa/Tripoli",
            "models": {
                "payment_attempts": {
                    "model_name": "payment_attempts",
                    "table_name": "payment_attempts",
                    "domain": "PAYMENTS",
                    "columns": {
                        "id": {"name": "id", "sensitivity": "PUBLIC", "column_type": "uuid"},
                        "merchant_id": {"name": "merchant_id", "sensitivity": "INTERNAL", "column_type": "uuid"},
                        "customer_email": {"name": "customer_email", "sensitivity": "PII_MASKED", "redaction_strategy": "MASK_MIDDLE", "column_type": "string"}
                    },
                    "required_authorities": ["merchant:read"],
                    "natural_roles": ["OPERATOR"],
                    "merchant_scopable": {"merchant_id_column": "merchant_id"},
                    "relations": {
                        "merchant": {"name": "merchant", "target_model": "merchants", "source_key": "merchant_id", "target_key": "id", "cardinality": "MANY_TO_ONE"}
                    },
                    "max_rows_returned": 10000
                }
            },
            "enums": {"Currency": ["LYD", "USD"]},
            "conflict_rules": [{
                "domain_a": "COMPLIANCE_AML",
                "domain_b": "OPERATIONS",
                "conflict_code": "X",
                "description": "d",
                "resolution_hint": "r"
            }]
        });
        let parsed = HostSnapshot::parse(&snapshot.to_string());
        assert_eq!(parsed.host.institution_name, "Bank");
        let model = parsed
            .catalog
            .models
            .get("payment_attempts")
            .expect("model");
        assert_eq!(model.domain, Domain::Payments);
        assert_eq!(
            model.columns["customer_email"].sensitivity,
            Sensitivity::PiiMasked
        );
        assert_eq!(
            model.columns["customer_email"]
                .redaction_strategy
                .as_deref(),
            Some("MASK_MIDDLE")
        );
        assert_eq!(
            model
                .merchant_scopable
                .as_ref()
                .map(|value| value.merchant_id_column.as_str()),
            Some("merchant_id")
        );
        assert_eq!(model.relations["merchant"].target_model, "merchants");
        assert_eq!(parsed.catalog.enums["Currency"].len(), 2);
        assert_eq!(parsed.catalog.conflict_rules.len(), 1);
        assert_eq!(parsed.catalog.roles.len(), STAFF_ROLES.len());
    }

    #[test]
    fn the_merchant_view_is_the_stricter_host() {
        let host = ReportHost::default();
        let merchant = host.merchant_view();
        assert_eq!(merchant.limits.max_datasets_per_report, 6);
        assert_eq!(merchant.limits.max_asset_zip_bytes, 2 * 1024 * 1024);
        assert_eq!(
            merchant.supported_locales,
            vec!["en".to_owned(), "ar".to_owned()]
        );
        assert!(merchant.pii_unmask_authorities.is_empty());
        assert_eq!(merchant.institution_name, host.institution_name);
    }

    #[test]
    fn merchant_safe_spec_strips_the_query_ast() {
        let spec = json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "report": {"code": "x"},
            "suggested_access": {"roles": ["OPERATOR"]},
            "datasets": [{
                "dataset_id": "ds",
                "from_model": "payment_attempts",
                "from_alias": "t0",
                "where": {"kind": "PREDICATE"},
                "select": [{"alias": "total", "expression": "SUM", "column": "amount", "format_hint": "CURRENCY_MINOR"}],
                "window_fields": [{"alias": "rank", "format_hint": "INTEGER"}]
            }],
            "sections": []
        });
        let safe = merchant_safe_spec(&spec);
        assert!(safe.get("suggested_access").is_none());
        let dataset = &safe["datasets"][0];
        assert_eq!(dataset["dataset_id"], "ds");
        assert!(dataset.get("from_model").is_none());
        assert!(dataset.get("where").is_none());
        assert_eq!(dataset["select"][0]["alias"], "total");
        assert_eq!(dataset["select"][0]["format_hint"], "CURRENCY_MINOR");
        assert_eq!(dataset["window_fields"][0]["alias"], "rank");
    }

    #[test]
    fn the_repair_prompt_matches_the_ts_layout() {
        let diagnostics = vec![
            ReportDiagnostic::error(1, "datasets[0]", "UNKNOWN_MODEL", "Bad model")
                .with_hint("Use a real model."),
            ReportDiagnostic::warning(3, "datasets", "ZERO_NATURAL_ROLE_INTERSECTION", "No role"),
        ];
        let prompt = build_report_repair_prompt("{\"a\":1}", &diagnostics);
        assert!(prompt.starts_with(
            "The Report Descriptor Spec you generated failed verification in the Report Engine Studio."
        ));
        assert!(prompt.contains("### Verification Errors (1)"));
        assert!(prompt.contains("1. **[Layer 1 — UNKNOWN_MODEL]** at `datasets[0]`: Bad model"));
        assert!(prompt.contains("- **How to fix:** Use a real model."));
        assert!(prompt.contains("### Warnings (1)"));
        assert!(prompt.contains("### Original Spec Submitted"));
        assert!(prompt.ends_with("```"));
    }
}
