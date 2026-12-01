//! Layer 1-3 verification: references, model eligibility, merchant isolation, chrome selection
//! and suggested access.
//!
//! Ports:
//! - `core-back/lib/reportEngineSdk/verifier/SpecReferenceValidator.ts` (dataset/field registry,
//!   `UNKNOWN_TRANSFORM_DATASET`, `UNKNOWN_SECTION_DATASET`, `UNKNOWN_SECTION_FIELD`, asset checks)
//! - `core-back/lib/reportEngineSdk/verifier/QuerySafetyAndOptValidator.ts` (`MODEL_NOT_REPORTABLE`)
//! - `core-back/lib/reportEngineSdk/verifier/MerchantScopeValidator.ts` (merchant isolation)
//! - `core-back/lib/reportEngineSdk/verifier/SpecStructuralValidator.ts`
//!   (`UNSUPPORTED_TEMPLATE_TOKEN`)
//! - `core-back/lib/reportEngineSdk/verifier/AuthorityInferenceEngine.ts` (suggested-access
//!   warnings, `SUGGESTED_ACCESS_CONFLICT`, `ZERO_NATURAL_ROLE_INTERSECTION`)
//!
//! The pure query-safety layer is in [`validate_query_safety`]: `INDEXED_FILTER_REQUIRED`, the
//! `optimizationRule.mandatoryFilterColumns` bounded-range rules and their input validation. The
//! `EXPLAIN` cost/sequential-scan half needs PostgreSQL and runs in the report host's dry run
//! (`report_host::verify`); nothing in this file executes SQL.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::authority::{infer_authorities, is_reportable_model, Catalog, CatalogModel, Domain};
use crate::diagnostics::{
    codes, ReportDiagnostic, Severity, LAYER_ASSETS, LAYER_AUTHORITY, LAYER_QUERY, LAYER_STRUCTURE,
};
use crate::limits;
use crate::spec::{
    AudienceScope, DatasetSpec, InputSpec, ReportSpec, SectionSpec, SectionType, TransformOperation,
};
use crate::transcript::catalog::{MandatoryFilter, TranscriptCatalog};

/// Verification knobs.
#[derive(Debug, Clone, Copy, Default)]
pub struct VerificationOptions<'a> {
    /// Published chrome codes. `None` skips the registry membership check (the code is still
    /// required when the mode is `SPECIFIC_CHROME_CODE`); `Some(&[])` means "no chrome exists".
    pub published_chrome_codes: Option<&'a [&'a str]>,
}

/// dataset id → field names (`"*"` marks a data-dependent pivot output).
type FieldRegistry = BTreeMap<String, BTreeSet<String>>;

fn initial_field_registry(spec: &ReportSpec) -> FieldRegistry {
    let mut registry = FieldRegistry::new();
    for dataset in &spec.datasets {
        let mut fields: BTreeSet<String> = dataset
            .select
            .iter()
            .map(|select| select.alias.clone())
            .collect();
        for window in &dataset.window_fields {
            fields.insert(window.alias.clone());
        }
        registry.insert(dataset.dataset_id.clone(), fields);
    }
    registry
}

fn computed_column_owners(spec: &ReportSpec) -> BTreeMap<String, String> {
    let mut owners = BTreeMap::new();
    for transform in &spec.transforms {
        if transform.operation == TransformOperation::ComputeColumn {
            if let (Some(column), Some(dataset)) = (
                transform.output_column.as_deref(),
                transform.target_dataset_id.as_deref(),
            ) {
                owners.insert(column.to_owned(), dataset.to_owned());
            }
        }
    }
    owners
}

fn apply_transform_to_registry(
    transform: &crate::spec::TransformSpec,
    registry: &mut FieldRegistry,
) {
    match transform.operation {
        TransformOperation::ComputeColumn => {
            if let (Some(target), Some(column)) = (
                transform.target_dataset_id.as_deref(),
                transform.output_column.as_deref(),
            ) {
                registry
                    .entry(target.to_owned())
                    .or_default()
                    .insert(column.to_owned());
            }
        }
        TransformOperation::JoinDatasets => {
            let mut fields = BTreeSet::new();
            for dataset in [
                transform.left_dataset_id.as_deref(),
                transform.right_dataset_id.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                if let Some(existing) = registry.get(dataset) {
                    fields.extend(existing.iter().cloned());
                }
            }
            if let Some(output) = transform.output_dataset_id.as_deref() {
                registry.insert(output.to_owned(), fields);
            }
        }
        TransformOperation::PivotDataset => {
            let mut fields = BTreeSet::new();
            if let Some(row_key) = transform.row_key.as_deref() {
                fields.insert(row_key.to_owned());
            }
            fields.insert("*".to_owned());
            if let Some(output) = transform.output_dataset_id.as_deref() {
                registry.insert(output.to_owned(), fields);
            }
        }
        TransformOperation::CompareWithAsset => {
            let mut fields = transform
                .source_dataset_id
                .as_deref()
                .and_then(|source| registry.get(source).cloned())
                .unwrap_or_default();
            fields.insert("_asset_matched".to_owned());
            fields.insert("_has_discrepancy".to_owned());
            for compare in &transform.compare_fields {
                fields.insert(compare.asset_field.clone());
                if let Some(output) = &compare.output_field {
                    fields.insert(output.clone());
                }
                fields.insert(format!("{}_expected", compare.dataset_field));
                fields.insert(format!("{}_variance", compare.dataset_field));
            }
            if let Some(output) = transform.output_dataset_id.as_deref() {
                registry.insert(output.to_owned(), fields);
            }
        }
        TransformOperation::Unknown => {}
    }
}

fn format_available<'a>(fields: impl Iterator<Item = &'a String>, limit: usize) -> String {
    let mut list: Vec<&str> = fields
        .map(String::as_str)
        .filter(|field| *field != "*")
        .collect();
    list.sort_unstable();
    if list.is_empty() {
        return "(none)".to_owned();
    }
    if list.len() > limit {
        format!("{} … ({} total)", list[..limit].join(", "), list.len())
    } else {
        list.join(", ")
    }
}

fn levenshtein(left: &str, right: &str) -> usize {
    let a: Vec<char> = left.to_lowercase().chars().collect();
    let b: Vec<char> = right.to_lowercase().chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (index, character) in a.iter().enumerate() {
        let mut diagonal = previous[0];
        if let Some(first) = previous.first_mut() {
            *first = index + 1;
        }
        for (position, candidate) in b.iter().enumerate() {
            let above = previous[position + 1];
            let cost = usize::from(character != candidate);
            let best = (previous[position + 1] + 1)
                .min(previous[position] + 1)
                .min(diagonal + cost);
            previous[position + 1] = best;
            diagonal = above;
        }
    }
    previous[b.len()]
}

fn closest_match<'a>(value: &str, candidates: impl Iterator<Item = &'a String>) -> Option<&'a str> {
    let mut best: Option<&str> = None;
    let mut best_distance = usize::MAX;
    for candidate in candidates {
        if candidate == "*" || candidate == value {
            continue;
        }
        let distance = levenshtein(value, candidate);
        if distance < best_distance {
            best = Some(candidate);
            best_distance = distance;
        }
    }
    let threshold = std::cmp::max(2, value.chars().count() / 3);
    if best_distance <= threshold {
        best
    } else {
        None
    }
}

fn did_you_mean(suggestion: Option<&str>) -> String {
    suggestion.map_or_else(String::new, |field| format!(" Did you mean \"{field}\"?"))
}

fn dataset_hint(
    registry: &FieldRegistry,
    computed_owners: &BTreeMap<String, String>,
    missing: &str,
) -> String {
    if let Some(owner) = computed_owners.get(missing) {
        return format!(
            "\"{missing}\" is an output_column on dataset \"{owner}\", not a dataset. Set target_dataset_id to \"{owner}\" (COMPUTE_COLUMN does not create datasets)."
        );
    }
    format!(
        "Reference a dataset declared in datasets[] or an earlier transform output.{}",
        did_you_mean(closest_match(missing, registry.keys()))
    )
}

fn check_field(
    registry: &FieldRegistry,
    computed_owners: &BTreeMap<String, String>,
    dataset: &str,
    field: &str,
    path: &str,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    let Some(fields) = registry.get(dataset) else {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_STRUCTURE,
                path,
                codes::UNKNOWN_SECTION_DATASET,
                format!(
                    "Section references unknown dataset \"{dataset}\". Available datasets and transform outputs: {}.",
                    format_available(registry.keys(), 30)
                ),
            )
            .with_hint(dataset_hint(registry, computed_owners, dataset)),
        );
        return;
    };
    if !fields.contains(field) && !fields.contains("*") {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_STRUCTURE,
                path,
                codes::UNKNOWN_SECTION_FIELD,
                format!(
                    "Section field \"{field}\" is not selected or produced by dataset \"{dataset}\". Available fields: {}.",
                    format_available(fields.iter(), 30)
                ),
            )
            .with_hint(format!(
                "Use a select alias, window alias or transform output field from the dataset.{}",
                did_you_mean(closest_match(field, fields.iter()))
            )),
        );
    }
}

/// `{{token}}` occurrences in a report HTML template. Only `{{$t.<key>}}` is supported.
fn unsupported_template_tokens(template: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            break;
        };
        let token = after_open[..close].trim();
        if !token.starts_with("$t.") {
            tokens.push(token.to_owned());
        }
        rest = &after_open[close + 2..];
    }
    tokens
}

fn section_field_references(section: &SectionSpec) -> Vec<(String, String, String)> {
    let mut references = Vec::new();
    let path = format!("sections({})", section.section_id);
    match section.section_type {
        SectionType::KpiGrid => {
            for (index, card) in section.cards.iter().enumerate() {
                references.push((
                    card.dataset_id.clone(),
                    card.value_field.clone(),
                    format!("{path}.cards[{index}].value_field"),
                ));
                if let Some(delta) = card.delta_field.as_deref() {
                    references.push((
                        card.dataset_id.clone(),
                        delta.to_owned(),
                        format!("{path}.cards[{index}].delta_field"),
                    ));
                }
            }
        }
        SectionType::DataTable => {
            if let Some(dataset) = section.dataset_id.as_deref() {
                for (index, column) in section.columns.list().iter().enumerate() {
                    references.push((
                        dataset.to_owned(),
                        column.field.clone(),
                        format!("{path}.columns[{index}].field"),
                    ));
                }
            }
        }
        SectionType::Chart => {
            if let Some(dataset) = section.dataset_id.as_deref() {
                if let Some(field) = section.x_field.as_deref() {
                    references.push((
                        dataset.to_owned(),
                        field.to_owned(),
                        format!("{path}.x_field"),
                    ));
                }
                for (index, series) in section.series.iter().enumerate() {
                    references.push((
                        dataset.to_owned(),
                        series.field.clone(),
                        format!("{path}.series[{index}].field"),
                    ));
                }
            }
        }
        SectionType::VectorDraw => {
            for (index, node) in section.nodes.iter().enumerate() {
                if let Some(binding) = &node.value_binding {
                    references.push((
                        binding.dataset_id.clone(),
                        binding.field.clone(),
                        format!("{path}.nodes[{index}].value_binding.field"),
                    ));
                }
            }
        }
        SectionType::HtmlTemplate
        | SectionType::ImageBanner
        | SectionType::PageBreak
        | SectionType::Unknown => {}
    }
    references
}

fn validate_assets(spec: &ReportSpec, diagnostics: &mut Vec<ReportDiagnostic>) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for (index, asset) in spec.required_assets().iter().enumerate() {
        if keys.contains(&asset.asset_key) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_ASSETS,
                    format!("required_assets[{index}].asset_key"),
                    "DUPLICATE_ASSET_KEY",
                    format!(
                        "Asset key \"{}\" is declared more than once.",
                        asset.asset_key
                    ),
                )
                .with_hint("Give every required asset a unique asset_key."),
            );
        }
        keys.insert(asset.asset_key.clone());
        let purpose = asset.purpose.as_deref().unwrap_or_default();
        let mime = asset.mime_type.as_deref().unwrap_or_default();
        if purpose == "COMPARISON_BASELINE_DATA" && !matches!(mime, "application/json" | "text/csv")
        {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_ASSETS,
                    format!("required_assets[{index}]"),
                    "COMPARISON_ASSET_MIME_INVALID",
                    "A comparison baseline must be application/json or text/csv.",
                )
                .with_hint("Use a JSON or CSV comparison asset."),
            );
        }
        if purpose == "VISUAL_IMAGE" && !mime.starts_with("image/") {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_ASSETS,
                    format!("required_assets[{index}]"),
                    "VISUAL_ASSET_MIME_INVALID",
                    "A visual asset must be an image MIME type.",
                )
                .with_hint("Use image/png, image/jpeg, image/webp or image/svg+xml."),
            );
        }
    }
    keys
}

fn validate_inputs(spec: &ReportSpec, catalog: &Catalog, diagnostics: &mut Vec<ReportDiagnostic>) {
    let declared: Vec<&str> = spec.input_keys();
    for (index, input) in spec.inputs.iter().enumerate() {
        if let Some(dependency) = input
            .autocomplete
            .as_ref()
            .and_then(|autocomplete| autocomplete.depends_on_input.as_deref())
        {
            if !declared.contains(&dependency) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_STRUCTURE,
                        format!("inputs[{index}].autocomplete.depends_on_input"),
                        "UNKNOWN_INPUT_DEPENDENCY",
                        format!(
                            "Autocomplete dependency \"{dependency}\" is not a declared input."
                        ),
                    )
                    .with_hint("Point depends_on_input at a declared input key."),
                );
            }
        }
        if let Some(autocomplete) = &input.autocomplete {
            if !catalog
                .autocomplete_sources
                .iter()
                .any(|source| source == &autocomplete.source)
            {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_STRUCTURE,
                        format!("inputs[{index}].autocomplete.source"),
                        "UNKNOWN_AUTOCOMPLETE_SOURCE",
                        format!(
                            "Autocomplete source \"{}\" is not registered by the host.",
                            autocomplete.source
                        ),
                    )
                    .with_hint("Use one of the transcript autocomplete sources."),
                );
            }
        }
    }
}

fn validate_models(spec: &ReportSpec, catalog: &Catalog, diagnostics: &mut Vec<ReportDiagnostic>) {
    for (index, dataset) in spec.datasets.iter().enumerate() {
        let base_path = format!("datasets[{index}]({})", dataset.dataset_id);
        let models = std::iter::once((
            dataset.from_model.as_str(),
            format!("{base_path}.from_model"),
        ))
        .chain(dataset.joins.iter().enumerate().map(|(join_index, join)| {
            (
                join.target_model.as_str(),
                format!("{base_path}.joins[{join_index}].target_model"),
            )
        }));
        for (model_name, path) in models {
            match catalog.model(model_name) {
                None => diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        path,
                        codes::UNKNOWN_MODEL,
                        format!("Model \"{model_name}\" does not exist in the report catalog."),
                    )
                    .with_hint("Use only models listed in the transcript."),
                ),
                Some(model) if !is_reportable_model(&model.table_name) => diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        path,
                        codes::MODEL_NOT_REPORTABLE,
                        format!(
                            "Model \"{model_name}\" (table \"{}\") is engine/operational plumbing and is not reportable.",
                            model.table_name
                        ),
                    )
                    .with_hint("Use a business model listed in the transcript catalog."),
                ),
                Some(_) => {}
            }
        }
    }
}

/// The `where` tree must carry `column = inputKey` on `alias`; an OR branch without it would let
/// a merchant escape its scope.
fn has_scope_predicate(
    where_filter: &Value,
    column: &str,
    dataset: &DatasetSpec,
    alias: &str,
    input_key: &str,
) -> bool {
    let Some(object) = where_filter.as_object() else {
        return false;
    };
    if matches!(object.get("kind").and_then(Value::as_str), Some("GROUP")) {
        let Some(Value::Array(conditions)) = object.get("conditions") else {
            return false;
        };
        let logic = object.get("logic").and_then(Value::as_str).unwrap_or("AND");
        let matches =
            |condition: &Value| has_scope_predicate(condition, column, dataset, alias, input_key);
        return if logic == "AND" {
            conditions.iter().any(matches)
        } else {
            conditions.iter().all(matches)
        };
    }
    let predicate_column = object.get("column").and_then(Value::as_str);
    let predicate_alias = object
        .get("table_alias")
        .and_then(Value::as_str)
        .unwrap_or(dataset.from_alias.as_str());
    let operator = object.get("op").and_then(Value::as_str);
    let binding = object.get("binding").and_then(Value::as_object);
    let binding_source = binding
        .and_then(|binding| binding.get("source"))
        .and_then(Value::as_str);
    let binding_key = binding
        .and_then(|binding| binding.get("input_key"))
        .and_then(Value::as_str);
    predicate_column == Some(column)
        && predicate_alias == alias
        && operator == Some("eq")
        && binding_source == Some("INPUT")
        && binding_key == Some(input_key)
}

/* ------------------------------------------------- query safety (layer 2) */

/// The group logic of a `WhereFilterNode`, or `None` for a predicate.
fn where_group_logic(node: &Map<String, Value>) -> Option<&str> {
    let kind = node.get("kind").and_then(Value::as_str);
    if kind == Some("GROUP") || (kind.is_none() && node.get("conditions").is_some()) {
        Some(node.get("logic").and_then(Value::as_str).unwrap_or("AND"))
    } else {
        None
    }
}

/// Every predicate under the top-level AND chain, regardless of column
/// (`collectPredicatesInAnd`). OR branches do not count: a mandatory filter must hold for every
/// row, not only some branch.
fn collect_predicates_in_and<'a>(node: &'a Value, out: &mut Vec<&'a Map<String, Value>>) {
    let Some(object) = node.as_object() else {
        return;
    };
    if let Some(logic) = where_group_logic(object) {
        if logic == "AND" {
            if let Some(Value::Array(conditions)) = object.get("conditions") {
                for child in conditions {
                    collect_predicates_in_and(child, out);
                }
            }
        }
        return;
    }
    out.push(object);
}

fn predicates_in_and<'a>(
    node: &'a Value,
    column: &str,
    dataset: &DatasetSpec,
    alias: &str,
) -> Vec<&'a Map<String, Value>> {
    let mut all = Vec::new();
    collect_predicates_in_and(node, &mut all);
    all.into_iter()
        .filter(|predicate| {
            predicate.get("column").and_then(Value::as_str) == Some(column)
                && predicate
                    .get("table_alias")
                    .and_then(Value::as_str)
                    .unwrap_or(dataset.from_alias.as_str())
                    == alias
        })
        .collect()
}

fn predicate_op(predicate: &Map<String, Value>) -> &str {
    predicate
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn predicate_binding(predicate: &Map<String, Value>) -> Option<&Map<String, Value>> {
    predicate.get("binding").and_then(Value::as_object)
}

fn binding_source(binding: &Map<String, Value>) -> Option<&str> {
    binding.get("source").and_then(Value::as_str)
}

fn binding_input_key(binding: &Map<String, Value>) -> Option<&str> {
    binding.get("input_key").and_then(Value::as_str)
}

/// The compiler's operator key: `between` stays, `gte`/`gt`/`lte`/`lt` fold to `gte_lte`.
fn operator_key(operator: &str) -> &str {
    match operator {
        "gte" | "gt" | "lte" | "lt" => "gte_lte",
        other => other,
    }
}

/// `(start, end)` of a literal `between` binding (array pair or `{start,end}`).
fn literal_range(binding: &Map<String, Value>) -> Option<(String, String)> {
    match binding.get("value") {
        Some(Value::Array(items)) if items.len() == 2 => {
            let start = items[0].as_str()?;
            let end = items[1].as_str()?;
            Some((start.to_owned(), end.to_owned()))
        }
        Some(Value::Object(range)) => {
            let start = range.get("start").and_then(Value::as_str)?;
            let end = range.get("end").and_then(Value::as_str)?;
            Some((start.to_owned(), end.to_owned()))
        }
        _ => None,
    }
}

fn days_between(start: &str, end: &str) -> Option<f64> {
    let start = crate::time::parse_iso_epoch_ms(start)?;
    let end = crate::time::parse_iso_epoch_ms(end)?;
    Some(crate::time::range_days(start, end))
}

fn input_by_key<'a>(spec: &'a ReportSpec, key: &str) -> Option<&'a InputSpec> {
    spec.inputs.iter().find(|input| input.key == key)
}

fn input_max_range_days(input: Option<&InputSpec>) -> Option<u32> {
    input
        .and_then(|input| input.extra.get("validation"))
        .and_then(|validation| validation.get("max_range_days"))
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
}

fn input_has_default(input: &InputSpec) -> bool {
    input.extra.contains_key("default_value")
}

/// `validateMandatoryInputBounds`: a mandatory-filter input must be required (or defaulted) and
/// carry a `max_range_days` no wider than the model's cap.
fn validate_mandatory_input_bounds(
    input_key: &str,
    column: &str,
    max_days: u32,
    spec: &ReportSpec,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    let input = input_by_key(spec, input_key);
    if input.is_some_and(|input| input.required != Some(true) && !input_has_default(input)) {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("inputs({input_key})"),
                codes::MANDATORY_FILTER_INPUT_NOT_REQUIRED,
                format!(
                    "Input \"{input_key}\" bounds mandatory column \"{column}\" but is optional with no default."
                ),
            )
            .with_hint("Make the input required or give it a default value."),
        );
    }
    if input_max_range_days(input).is_none_or(|days| days == 0 || days > max_days) {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("inputs({input_key}).validation.max_range_days"),
                codes::PARTITION_DATE_RANGE_UNBOUNDED,
                format!(
                    "Input \"{input_key}\" filters partitioned column \"{column}\" and must set validation.max_range_days <= {max_days}."
                ),
            )
            .with_hint(format!(
                "Set \"validation\": {{ \"max_range_days\": {max_days} }} on input \"{input_key}\"."
            )),
        );
    }
}

/// True when any top-level AND predicate targets an indexed column of the dataset alias.
fn has_indexed_predicate(
    dataset: &DatasetSpec,
    catalog: &Catalog,
    metadata: &TranscriptCatalog,
) -> bool {
    let mut predicates = Vec::new();
    if let Some(where_filter) = &dataset.where_filter {
        collect_predicates_in_and(where_filter, &mut predicates);
    }
    predicates.into_iter().any(|predicate| {
        let column = predicate.get("column").and_then(Value::as_str);
        let alias = predicate
            .get("table_alias")
            .and_then(Value::as_str)
            .unwrap_or(dataset.from_alias.as_str());
        let Some(column) = column else {
            return false;
        };
        let Some(model) = alias_model(dataset, catalog, alias) else {
            return false;
        };
        metadata
            .get(&model.table_name)
            .and_then(|model| model.columns.iter().find(|entry| entry.name == column))
            .is_some_and(|entry| entry.indexed)
    })
}

/// The model's released `optimizationRule`, when the catalogue has one.
fn model_optimization<'a>(
    model: &CatalogModel,
    metadata: &'a TranscriptCatalog,
) -> Option<&'a crate::transcript::catalog::TranscriptModel> {
    metadata.get(&model.table_name)
}

/// `validateQueriesAndOptimizations` — the pure half.
///
/// Enforces the released `optimizationRule`: a model with `requireIndexedFilter` needs one
/// top-level AND predicate on an indexed column, and every `mandatoryFilterColumns` entry needs a
/// bounded predicate (`between`, or a gte+lt(e) pair from one required daterange input with
/// `max_range_days`). `omit_if_empty` on a mandatory predicate is always an error. The EXPLAIN
/// cost and sequential-scan checks run in the report host's dry run (they need PostgreSQL).
#[must_use]
pub fn validate_query_safety(spec: &ReportSpec, catalog: &Catalog) -> Vec<ReportDiagnostic> {
    let metadata = TranscriptCatalog::released();
    let mut diagnostics = Vec::new();
    for (index, dataset) in spec.datasets.iter().enumerate() {
        let base_path = format!("datasets[{index}]({})", dataset.dataset_id);
        let Some(model) = catalog.model(&dataset.from_model) else {
            continue;
        };
        let Some(released) = model_optimization(model, metadata) else {
            continue;
        };
        if released.require_indexed_filter && !has_indexed_predicate(dataset, catalog, metadata) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.where"),
                    codes::INDEXED_FILTER_REQUIRED,
                    format!(
                        "Query on \"{}\" must include at least one indexed-column predicate.",
                        dataset.from_model
                    ),
                )
                .with_hint(
                    "Filter on an indexed column such as an id, status, merchant_id or created_at.",
                ),
            );
        }
        for mandatory in &released.mandatory_filters {
            validate_mandatory_filter(spec, dataset, &base_path, mandatory, &mut diagnostics);
        }
    }
    diagnostics
}

fn validate_mandatory_filter(
    spec: &ReportSpec,
    dataset: &DatasetSpec,
    base_path: &str,
    mandatory: &MandatoryFilter,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    let Some(where_filter) = &dataset.where_filter else {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("{base_path}.where"),
                codes::MANDATORY_PARTITION_FILTER_MISSING,
                format!(
                    "Query on \"{}\" MUST filter on \"{}\" ({}).",
                    dataset.from_model, mandatory.column, mandatory.rationale
                ),
            )
            .with_hint(format!(
                "Add a bounded {} filter, e.g. a daterange input bound to \"{}\".",
                mandatory.column, mandatory.column
            )),
        );
        return;
    };
    let predicates = predicates_in_and(
        where_filter,
        &mandatory.column,
        dataset,
        dataset.from_alias.as_str(),
    );
    if predicates.is_empty() {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("{base_path}.where"),
                codes::MANDATORY_PARTITION_FILTER_MISSING,
                format!(
                    "Query on \"{}\" MUST filter on \"{}\" ({}).",
                    dataset.from_model, mandatory.column, mandatory.rationale
                ),
            )
            .with_hint(format!(
                "Add a bounded {} filter, e.g. a daterange input bound to \"{}\".",
                mandatory.column, mandatory.column
            )),
        );
        return;
    }
    let allowed: Vec<&str> = if mandatory.allowed_operators.is_empty() {
        vec!["between", "gte_lte"]
    } else {
        mandatory
            .allowed_operators
            .iter()
            .map(String::as_str)
            .collect()
    };
    for predicate in &predicates {
        let operator = predicate_op(predicate);
        if let Some(binding) = predicate_binding(predicate) {
            if binding_source(binding) == Some("INPUT")
                && binding
                    .get("omit_if_empty")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.where"),
                        codes::MANDATORY_FILTER_OPTIONAL_BINDING,
                        format!(
                            "The mandatory filter on \"{}\" uses binding.omit_if_empty, so the predicate can disappear at runtime.",
                            mandatory.column
                        ),
                    )
                    .with_hint("Remove omit_if_empty from a mandatory partition filter."),
                );
            }
        }
        if !allowed.contains(&operator_key(operator)) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.where"),
                    codes::MANDATORY_FILTER_OPERATOR_NOT_ALLOWED,
                    format!(
                        "Operator \"{operator}\" on mandatory column \"{}\" is not allowed ({}).",
                        mandatory.column,
                        allowed.join(", ")
                    ),
                )
                .with_hint(format!(
                    "Use one of the allowed operators on \"{}\".",
                    mandatory.column
                )),
            );
        }
    }
    let between = predicates
        .iter()
        .find(|predicate| predicate_op(predicate) == "between");
    let lower = predicates
        .iter()
        .find(|predicate| matches!(predicate_op(predicate), "gte" | "gt"));
    let upper = predicates
        .iter()
        .find(|predicate| matches!(predicate_op(predicate), "lte" | "lt"));
    let lower_input = lower
        .and_then(|predicate| predicate_binding(predicate))
        .filter(|binding| binding_source(binding) == Some("INPUT"));
    let upper_input = upper
        .and_then(|predicate| predicate_binding(predicate))
        .filter(|binding| binding_source(binding) == Some("INPUT"));
    let pair_uses_same_input = match (lower_input, upper_input) {
        (Some(lower), Some(upper)) => {
            binding_input_key(lower) == binding_input_key(upper)
                && lower.get("range_bound").and_then(Value::as_str) == Some("START")
                && upper.get("range_bound").and_then(Value::as_str) == Some("END")
        }
        _ => false,
    };
    let lower_literal = lower
        .and_then(|predicate| predicate_binding(predicate))
        .and_then(binding_source)
        == Some("LITERAL");
    let upper_literal = upper
        .and_then(|predicate| predicate_binding(predicate))
        .and_then(binding_source)
        == Some("LITERAL");
    let pair_uses_literals = lower_literal && upper_literal;
    if between.is_none() && !pair_uses_same_input && !pair_uses_literals {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("{base_path}.where"),
                codes::MANDATORY_PARTITION_FILTER_UNBOUNDED,
                format!(
                    "The filter on \"{}\" is not a bounded range. Use op=\"between\" or a gte+lt(e) pair bound to the same required daterange input.",
                    mandatory.column
                ),
            )
            .with_hint(format!(
                "Add a bounded {} range (between, or gte+lt(e) from one daterange input).",
                mandatory.column
            )),
        );
        return;
    }
    let Some(max_days) = mandatory.max_date_range_days else {
        return;
    };
    if let Some(between) = between {
        if let Some(binding) = predicate_binding(between) {
            match binding_source(binding) {
                Some("INPUT") => {
                    if let Some(input_key) = binding_input_key(binding) {
                        validate_mandatory_input_bounds(
                            input_key,
                            &mandatory.column,
                            max_days,
                            spec,
                            diagnostics,
                        );
                    }
                }
                Some("LITERAL") => {
                    if let Some((start, end)) = literal_range(binding) {
                        if days_between(&start, &end).is_some_and(|days| days > f64::from(max_days))
                        {
                            diagnostics.push(
                                ReportDiagnostic::error(
                                    LAYER_QUERY,
                                    format!("{base_path}.where"),
                                    codes::PARTITION_DATE_RANGE_UNBOUNDED,
                                    format!(
                                        "Literal range on \"{}\" spans {} days; the maximum is {max_days}.",
                                        mandatory.column,
                                        days_between(&start, &end).unwrap_or_default().round() as i64
                                    ),
                                )
                                .with_hint(format!(
                                    "Use a bounded daterange input with validation.max_range_days <= {max_days}."
                                )),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    } else if pair_uses_same_input {
        if let Some(input_key) = lower_input.and_then(binding_input_key) {
            validate_mandatory_input_bounds(
                input_key,
                &mandatory.column,
                max_days,
                spec,
                diagnostics,
            );
        }
    }
}

/// `MERCHANT_REPORT_AUTOCOMPLETE_SOURCE_KEYS` plus the scope input's own `merchants` source.
fn merchant_safe_sources() -> &'static [&'static str] {
    &[
        "merchants",
        "applications",
        "currencies",
        "payment_links",
        "pos_terminals",
    ]
}

/// `validateMerchantReportScope`.
#[must_use]
pub fn validate_merchant_scope(spec: &ReportSpec, catalog: &Catalog) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    if !matches!(
        spec.audience(),
        AudienceScope::MerchantFacing | AudienceScope::Both
    ) {
        return diagnostics;
    }
    let Some(scope_key) = spec.merchant_scope_input_key() else {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                "report.merchant_scope_input_key",
                codes::MERCHANT_SCOPE_INPUT_MISSING,
                "A merchant-facing report must declare report.merchant_scope_input_key.",
            )
            .with_hint("Add an entity_autocomplete input bound to the \"merchants\" source and name it here."),
        );
        return diagnostics;
    };
    let Some(scope_input) = spec.inputs.iter().find(|input| input.key == scope_key) else {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                "report.merchant_scope_input_key",
                codes::MERCHANT_SCOPE_INPUT_MISSING,
                "A merchant-facing report must declare report.merchant_scope_input_key.",
            )
            .with_hint("Add an entity_autocomplete input bound to the \"merchants\" source and name it here."),
        );
        return diagnostics;
    };
    if scope_input.input_type != "entity_autocomplete"
        || scope_input
            .autocomplete
            .as_ref()
            .map(|autocomplete| autocomplete.source.as_str())
            != Some("merchants")
    {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("inputs({})", scope_input.key),
                codes::MERCHANT_SCOPE_INPUT_INVALID,
                "The merchant scope input must be an entity_autocomplete bound to the merchants source.",
            )
            .with_hint("Use type \"entity_autocomplete\" with autocomplete.source \"merchants\"."),
        );
    }

    for (index, input) in spec.inputs.iter().enumerate() {
        let Some(autocomplete) = &input.autocomplete else {
            continue;
        };
        if autocomplete.source == "merchants" && input.key != scope_key {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("inputs[{index}].autocomplete.source"),
                    codes::MERCHANT_EXTRA_MERCHANT_INPUT_FORBIDDEN,
                    format!("Only the merchant scope input \"{scope_key}\" may use the merchants autocomplete source."),
                )
                .with_hint("Remove the extra merchant input or make the report back-office only."),
            );
        }
        if !merchant_safe_sources().contains(&autocomplete.source.as_str()) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("inputs[{index}].autocomplete.source"),
                    codes::MERCHANT_AUTOCOMPLETE_SOURCE_NOT_ALLOWED,
                    format!(
                        "Autocomplete source \"{}\" is not available to a merchant-facing report.",
                        autocomplete.source
                    ),
                )
                .with_hint("Use the merchant scope input or one of the merchant autocomplete sources listed in the transcript."),
            );
        }
    }

    for (index, dataset) in spec.datasets.iter().enumerate() {
        let base_path = format!("datasets[{index}]({})", dataset.dataset_id);
        let aliases: Vec<(&str, Option<&crate::authority::CatalogModel>)> = std::iter::once((
            dataset.from_alias.as_str(),
            catalog.model(&dataset.from_model),
        ))
        .chain(
            dataset
                .joins
                .iter()
                .map(|join| (join.alias.as_str(), catalog.model(&join.target_model))),
        )
        .collect();
        for (alias, model) in aliases {
            let Some(model) = model else {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.from_model"),
                        codes::UNKNOWN_MODEL,
                        format!(
                            "Model \"{}\" or a joined model does not exist in the report catalog.",
                            dataset.from_model
                        ),
                    )
                    .with_hint("Use only models listed in the transcript."),
                );
                continue;
            };
            if matches!(
                model.domain,
                Domain::ComplianceAml | Domain::SecurityAudit | Domain::Gateways
            ) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.from_model"),
                        codes::MERCHANT_CONFIDENTIAL_DOMAIN_FORBIDDEN,
                        format!(
                            "Model \"{}\" belongs to {} and cannot appear in a merchant-facing report.",
                            model.model_name,
                            model.domain.as_str()
                        ),
                    )
                    .with_hint("Remove the model or make the report back-office only."),
                );
                continue;
            }
            let Some(scopable) = &model.merchant_scopable else {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.from_model"),
                        codes::MERCHANT_MODEL_OUT_OF_SCOPE,
                        format!(
                            "Model \"{}\" is not merchant-scopable and cannot appear in a merchant-facing report.",
                            model.model_name
                        ),
                    )
                    .with_hint("Remove the model or split the report into a back-office report."),
                );
                continue;
            };
            let scoped = dataset.where_filter.as_ref().is_some_and(|where_filter| {
                has_scope_predicate(
                    where_filter,
                    &scopable.merchant_id_column,
                    dataset,
                    alias,
                    scope_key,
                )
            });
            if !scoped {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.where"),
                        codes::MERCHANT_SCOPE_VIOLATION,
                        format!(
                            "Dataset \"{}\" queries merchant-scopable model \"{}\" without filtering \"{}\" by \"{scope_key}\".",
                            dataset.dataset_id, model.model_name, scopable.merchant_id_column
                        ),
                    )
                    .with_hint(format!(
                        "Add an equality predicate on \"{}\" bound to input \"{scope_key}\".",
                        scopable.merchant_id_column
                    )),
                );
            }
        }
    }

    diagnostics
}

fn validate_suggested_access(
    spec: &ReportSpec,
    catalog: &Catalog,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    if let Some(suggested) = &spec.suggested_access {
        for role in &suggested.roles {
            if !catalog.roles.iter().any(|candidate| candidate == role) {
                diagnostics.push(
                    ReportDiagnostic::warning(
                        LAYER_AUTHORITY,
                        "suggested_access.roles",
                        codes::UNKNOWN_SUGGESTED_ROLE,
                        format!("Suggested role \"{role}\" is not in the host roles catalogue."),
                    )
                    .with_hint("Use a role from the transcript."),
                );
            }
        }
        for authority in &suggested.authorities {
            if !catalog
                .authorities
                .iter()
                .any(|candidate| candidate == authority)
            {
                diagnostics.push(
                    ReportDiagnostic::warning(
                        LAYER_AUTHORITY,
                        "suggested_access.authorities",
                        codes::UNKNOWN_SUGGESTED_AUTHORITY,
                        format!("Suggested authority \"{authority}\" is not in the host authorities catalogue."),
                    )
                    .with_hint("Use an authority from the transcript."),
                );
            }
        }
    }

    // The authority inference runs for every report, like the TS Layer 3: a cross-domain report
    // with no common natural role is a warning even when the author suggested nothing.
    let inference = infer_authorities(spec, catalog);
    for detail in &inference.conflict_details {
        let severity = if detail.code == codes::ZERO_NATURAL_ROLE_INTERSECTION {
            Severity::Warning
        } else {
            Severity::Error
        };
        let path = if detail.code == codes::ZERO_NATURAL_ROLE_INTERSECTION {
            "datasets"
        } else {
            "suggested_access"
        };
        let diagnostic = ReportDiagnostic {
            layer: LAYER_AUTHORITY,
            severity,
            path: path.to_owned(),
            code: detail.code.clone(),
            message: detail.message.clone(),
            hint: Some(detail.resolution_hint.clone()),
        };
        diagnostics.push(diagnostic);
    }
}

/// Chrome selection checks: a `SPECIFIC_CHROME_CODE` mode must name an existing published code.
fn validate_chrome(
    spec: &ReportSpec,
    options: &VerificationOptions<'_>,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    use crate::spec::ChromeMode;
    let chrome = spec.chrome_selection();
    let checks: [(&str, ChromeMode, Option<&str>); 2] = [
        (
            "page_layout.header",
            chrome.header_mode,
            chrome.header_chrome_code.as_deref(),
        ),
        (
            "page_layout.footer",
            chrome.footer_mode,
            chrome.footer_chrome_code.as_deref(),
        ),
    ];
    for (path, mode, code) in checks {
        if mode != ChromeMode::SpecificChromeCode {
            continue;
        }
        let Some(code) = code else {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_STRUCTURE,
                    format!("{path}_chrome_code"),
                    codes::SPECIFIC_CHROME_CODE,
                    "SPECIFIC_CHROME_CODE requires the chrome code to be named.",
                )
                .with_hint(
                    "Set header_chrome_code / footer_chrome_code to a published chrome code.",
                ),
            );
            continue;
        };
        if let Some(published) = options.published_chrome_codes {
            if !published.contains(&code) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_STRUCTURE,
                        format!("{path}_chrome_code"),
                        codes::SPECIFIC_CHROME_CODE,
                        format!("Chrome code \"{code}\" is not published."),
                    )
                    .with_hint("Use a published chrome code, or GLOBAL_DEFAULT / NONE."),
                );
            }
        }
    }
}

/// The catalog model behind a dataset alias.
fn alias_model<'a>(
    dataset: &DatasetSpec,
    catalog: &'a Catalog,
    alias: &str,
) -> Option<&'a CatalogModel> {
    if alias == dataset.from_alias {
        return catalog.model(&dataset.from_model);
    }
    dataset
        .joins
        .iter()
        .find(|join| join.alias == alias)
        .and_then(|join| catalog.model(&join.target_model))
}

/// `joinedColumnHint`: point an unknown column at the join that owns it.
fn joined_column_hint(dataset: &DatasetSpec, column: &str, catalog: &Catalog) -> String {
    if let Some(joined) = dataset.joins.iter().find(|join| {
        catalog
            .model(&join.target_model)
            .is_some_and(|model| model.columns.contains_key(column))
    }) {
        return format!(
            " Column \"{column}\" exists on joined model \"{}\"; set \"table_alias\": \"{}\" on this clause.",
            joined.target_model, joined.alias
        );
    }
    if let Some(base) = catalog.model(&dataset.from_model) {
        for relation in base.relations.values() {
            let Some(target) = catalog.model(&relation.target_model) else {
                continue;
            };
            if target.columns.contains_key(column) {
                return format!(
                    " Column \"{column}\" does not exist on \"{}\" but exists on related model \"{}\". Add a join through relation \"{}\" (unique alias) and set that alias as \"table_alias\".",
                    dataset.from_model, relation.target_model, relation.name
                );
            }
        }
    }
    String::new()
}

fn is_known_input<'a>(spec: &'a ReportSpec, key: &str) -> Option<&'a crate::spec::InputSpec> {
    spec.inputs.iter().find(|input| input.key == key)
}

/// `validateWhereNode` (the pure half of `QuerySafetyAndOptValidator`): the alias, column,
/// secrecy and binding checks for one `where` node. Oracle-cost checks live in the dry run.
fn validate_where_node(
    node: &Value,
    dataset: &DatasetSpec,
    spec: &ReportSpec,
    catalog: &Catalog,
    path: &str,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    let Some(object) = node.as_object() else {
        return;
    };
    if object.get("kind").and_then(Value::as_str) == Some("GROUP") {
        if let Some(Value::Array(conditions)) = object.get("conditions") {
            for (index, child) in conditions.iter().enumerate() {
                validate_where_node(
                    child,
                    dataset,
                    spec,
                    catalog,
                    &format!("{path}.conditions[{index}]"),
                    diagnostics,
                );
            }
        }
        return;
    }
    let column = object
        .get("column")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let alias = object
        .get("table_alias")
        .and_then(Value::as_str)
        .unwrap_or(dataset.from_alias.as_str());
    let Some(model) = alias_model(dataset, catalog, alias) else {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("{path}.table_alias"),
                codes::UNKNOWN_TABLE_ALIAS,
                format!("Table alias \"{alias}\" is not declared by this dataset."),
            )
            .with_hint("Use the dataset's from_alias or a declared joins[].alias."),
        );
        return;
    };
    let Some(column_def) = model.columns.get(column) else {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("{path}.column"),
                codes::UNKNOWN_COLUMN,
                format!(
                    "Column \"{column}\" does not exist on model \"{}\".",
                    model.model_name
                ),
            )
            .with_hint(format!(
                "Use one of the documented columns for model \"{}\".{}",
                model.model_name,
                joined_column_hint(dataset, column, catalog)
            )),
        );
        return;
    };
    if column_def.sensitivity == crate::authority::Sensitivity::ForbiddenSecret {
        diagnostics.push(
            ReportDiagnostic::error(
                LAYER_QUERY,
                format!("{path}.column"),
                codes::FORBIDDEN_SECRET_COLUMN,
                format!("Column \"{column}\" is classified as FORBIDDEN_SECRET and can never be used by the Report Engine."),
            )
            .with_hint(format!("Remove \"{column}\" from the query.")),
        );
    }
    let operator = object.get("op").and_then(Value::as_str).unwrap_or_default();
    let input_binding = object
        .get("binding")
        .and_then(Value::as_object)
        .filter(|binding| binding.get("source").and_then(Value::as_str) == Some("INPUT"));
    if let Some(binding) = input_binding {
        let key = binding
            .get("input_key")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match is_known_input(spec, key) {
            None => diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{path}.binding.input_key"),
                    codes::UNKNOWN_INPUT_BINDING,
                    format!("WHERE predicate on \"{column}\" references unknown input \"{key}\"."),
                )
                .with_hint("Declare the input in inputs[] or bind a LITERAL/CONTEXT value."),
            ),
            Some(input) if operator == "between" && input.input_type != "daterange" => {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{path}.binding"),
                        codes::BETWEEN_REQUIRES_DATERANGE,
                        format!("BETWEEN on \"{column}\" must bind a daterange input."),
                    )
                    .with_hint(format!(
                        "Change input \"{}\" to type \"daterange\".",
                        input.key
                    )),
                );
            }
            Some(_) => {}
        }
    }
    if operator == "between" {
        let literal_binding = object
            .get("binding")
            .and_then(Value::as_object)
            .filter(|binding| binding.get("source").and_then(Value::as_str) == Some("LITERAL"));
        if let Some(binding) = literal_binding {
            let max_days = TranscriptCatalog::released()
                .get(&model.table_name)
                .and_then(|model| {
                    model
                        .mandatory_filters
                        .iter()
                        .find(|mandatory| mandatory.column == column)
                })
                .and_then(|mandatory| mandatory.max_date_range_days);
            if let (Some((start, end)), Some(max_days)) = (literal_range(binding), max_days) {
                if let Some(days) =
                    days_between(&start, &end).filter(|days| *days > f64::from(max_days))
                {
                    diagnostics.push(
                        ReportDiagnostic::error(
                            LAYER_QUERY,
                            format!("{path}.binding"),
                            codes::PARTITION_DATE_RANGE_UNBOUNDED,
                            format!(
                                "Literal BETWEEN range on \"{column}\" spans {} days; the maximum is {max_days}.",
                                days.round() as i64
                            ),
                        )
                        .with_hint(format!(
                            "Use a bounded daterange input with validation.max_range_days <= {max_days}."
                        )),
                    );
                }
            }
        }
    }
}

fn aggregates_numeric(column_type: Option<&str>) -> bool {
    !matches!(
        column_type,
        Some("string" | "enum" | "boolean" | "json" | "uuid" | "datetime")
    )
}

/// `validateDatasetReferences`: the pure dataset reference/type checks of
/// `QuerySafetyAndOptValidator.validateDatasetReferences`.
fn validate_dataset_references(
    spec: &ReportSpec,
    dataset: &DatasetSpec,
    base_path: &str,
    catalog: &Catalog,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    let Some(base_model) = catalog.model(&dataset.from_model) else {
        return;
    };
    let mut aliases: BTreeSet<&str> = BTreeSet::new();
    aliases.insert(dataset.from_alias.as_str());
    for (index, join) in dataset.joins.iter().enumerate() {
        if !aliases.insert(join.alias.as_str()) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.joins[{index}].alias"),
                    codes::DUPLICATE_TABLE_ALIAS,
                    format!("Join alias \"{}\" is used more than once.", join.alias),
                )
                .with_hint("Give each join a unique alias."),
            );
        }
        let relation = join
            .relation_name
            .as_deref()
            .and_then(|name| base_model.relations.get(name));
        let target = catalog.model(&join.target_model);
        let valid = relation
            .is_some_and(|relation| target.is_some() && relation.target_model == join.target_model);
        if !valid {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.joins[{index}]"),
                    codes::INVALID_JOIN_RELATION,
                    format!(
                        "Relation \"{}\" does not connect \"{}\" to \"{}\".",
                        join.relation_name.as_deref().unwrap_or_default(),
                        dataset.from_model,
                        join.target_model
                    ),
                )
                .with_hint("Use a relation listed in the transcript for the base model."),
            );
        }
        if let Some(additional) = &join.additional_on {
            validate_where_node(
                additional,
                dataset,
                spec,
                catalog,
                &format!("{base_path}.joins[{index}].additional_on"),
                diagnostics,
            );
        }
    }
    if let Some(where_filter) = &dataset.where_filter {
        validate_where_node(
            where_filter,
            dataset,
            spec,
            catalog,
            &format!("{base_path}.where"),
            diagnostics,
        );
    }

    let select_aliases: BTreeSet<&str> = dataset
        .select
        .iter()
        .map(|select| select.alias.as_str())
        .collect();
    for (index, group) in dataset.group_by.iter().enumerate() {
        if select_aliases.contains(group.as_str()) {
            continue;
        }
        if !base_model.columns.contains_key(group) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.group_by[{index}]"),
                    codes::UNKNOWN_COLUMN,
                    format!("GROUP BY field \"{group}\" is neither a select alias nor a base-model column."),
                )
                .with_hint("Group by a selected alias or a base-model column."),
            );
        }
    }
    for (index, order) in dataset.order_by.iter().enumerate() {
        if select_aliases.contains(order.field.as_str()) {
            continue;
        }
        if !base_model.columns.contains_key(&order.field) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.order_by[{index}]"),
                    codes::UNKNOWN_COLUMN,
                    format!(
                        "ORDER BY field \"{}\" is neither a select alias nor a base-model column.",
                        order.field
                    ),
                )
                .with_hint("Order by a selected alias or a base-model column."),
            );
        }
    }
    if let Some(Value::Array(having)) = dataset.extra.get("having") {
        for (index, condition) in having.iter().enumerate() {
            let alias = condition
                .get("select_alias")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let selected = dataset.select.iter().find(|select| select.alias == alias);
            if selected.is_none_or(|select| select.aggregate.is_none()) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.having[{index}]"),
                        codes::INVALID_HAVING_ALIAS,
                        format!("HAVING references \"{alias}\", which is not an aggregate select alias."),
                    )
                    .with_hint("Reference an aggregate select alias."),
                );
            }
        }
    }
    if !dataset.group_by.is_empty() {
        // A grouped query may only order/window by a select alias or a grouped expression.
        let grouped: BTreeSet<&str> = dataset.group_by.iter().map(String::as_str).collect();
        for (index, order) in dataset.order_by.iter().enumerate() {
            if !select_aliases.contains(order.field.as_str())
                && !grouped.contains(order.field.as_str())
            {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.order_by[{index}]"),
                        codes::GROUPED_ORDER_BY_REQUIRES_ALIAS,
                        format!("ORDER BY \"{}\" is not a select alias or grouped column, so the grouped query would be invalid.", order.field),
                    )
                    .with_hint("Order by a select alias or add the column to group_by."),
                );
            }
        }
        for (index, window) in dataset.window_fields.iter().enumerate() {
            for field in std::iter::once(window.target_field.as_str())
                .chain(window.partition_by.iter().map(String::as_str))
                .chain(window.order_by.iter().map(|order| order.field.as_str()))
            {
                if !select_aliases.contains(field) && !grouped.contains(field) {
                    diagnostics.push(
                        ReportDiagnostic::error(
                            LAYER_QUERY,
                            format!("{base_path}.window_fields[{index}]"),
                            codes::GROUPED_WINDOW_REQUIRES_ALIAS,
                            format!("Window field \"{field}\" is not a select alias or grouped column, so the grouped query would be invalid."),
                        )
                        .with_hint("Use a select alias or a grouped column in the window definition."),
                    );
                }
            }
        }
    }

    for select in &dataset.select {
        if select.column == "*" && select.aggregate.as_deref() == Some("COUNT") {
            continue;
        }
        let select_alias_name = select.table_alias.as_deref().unwrap_or(&dataset.from_alias);
        let Some(model) = alias_model(dataset, catalog, select_alias_name) else {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::UNKNOWN_TABLE_ALIAS,
                    format!("Table alias \"{select_alias_name}\" is not declared by this dataset."),
                )
                .with_hint("Use the dataset's from_alias or a declared joins[].alias."),
            );
            continue;
        };
        let Some(column) = model.columns.get(&select.column) else {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::UNKNOWN_COLUMN,
                    format!(
                        "Column \"{}\" does not exist on model \"{}\".",
                        select.column, model.model_name
                    ),
                )
                .with_hint(format!(
                    "Select only documented columns for model \"{}\".{}",
                    model.model_name,
                    joined_column_hint(dataset, &select.column, catalog)
                )),
            );
            continue;
        };
        if column.sensitivity == crate::authority::Sensitivity::ForbiddenSecret {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::FORBIDDEN_SECRET_COLUMN,
                    format!("Column \"{}\" is classified as FORBIDDEN_SECRET and can never be accessed by the Report Engine.", select.column),
                )
                .with_hint("Remove the column from the query select list."),
            );
        }
        let expression = select.expression.as_deref().unwrap_or("COLUMN");
        let aggregate = select.aggregate.as_deref();
        if expression == "AGE_DAYS" && column.type_name() != Some("datetime") {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::AGE_DAYS_REQUIRES_DATETIME,
                    format!(
                        "AGE_DAYS is only valid on a datetime column; \"{}\" is {}.",
                        select.column,
                        column.type_name().unwrap_or("unknown")
                    ),
                )
                .with_hint("Use AGE_DAYS on a timestamp column such as created_at or updated_at."),
            );
        }
        let aggregates_timestamp = matches!(aggregate, Some("SUM" | "AVG"))
            && column.type_name() == Some("datetime")
            && expression != "AGE_DAYS"
            && expression != "CASE_WHEN_ENUM";
        let aggregates_non_numeric = matches!(aggregate, Some("SUM" | "AVG"))
            && expression != "CASE_WHEN_ENUM"
            && expression != "AGE_DAYS"
            && !aggregates_numeric(column.type_name());
        if aggregates_timestamp {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::AGGREGATE_REQUIRES_NUMERIC,
                    format!(
                        "{} cannot be applied directly to datetime column \"{}\".",
                        aggregate.unwrap_or_default(),
                        select.column
                    ),
                )
                .with_hint("Use expression AGE_DAYS on the datetime column before AVG/SUM, or aggregate a numeric column."),
            );
        } else if aggregates_non_numeric {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::AGGREGATE_REQUIRES_NUMERIC,
                    format!(
                        "{} cannot be applied to {} column \"{}\".",
                        aggregate.unwrap_or_default(),
                        column.type_name().unwrap_or("unknown"),
                        select.column
                    ),
                )
                .with_hint("Aggregate a numeric column, or use CASE_WHEN_ENUM with numeric case_map values to count categories."),
            );
        }
        if expression == "MINOR_TO_MAJOR_DECIMAL" && !crate::query::is_minor_unit_column(column) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_QUERY,
                    format!("{base_path}.select.{}", select.alias),
                    codes::MINOR_TO_MAJOR_REQUIRES_MINOR_COLUMN,
                    format!(
                        "MINOR_TO_MAJOR_DECIMAL is only valid on a minor-unit column; \"{}\" is a major-unit column.",
                        select.column
                    ),
                )
                .with_hint("Remove the conversion (the column is already in major units) or select its synthetic _minor column."),
            );
        }
    }
    for (index, window) in dataset.window_fields.iter().enumerate() {
        for field in std::iter::once(window.target_field.as_str())
            .chain(window.partition_by.iter().map(String::as_str))
            .chain(window.order_by.iter().map(|order| order.field.as_str()))
        {
            if !select_aliases.contains(field) && !base_model.columns.contains_key(field) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_QUERY,
                        format!("{base_path}.window_fields[{index}]"),
                        codes::UNKNOWN_COLUMN,
                        format!("Window field \"{field}\" is neither a select alias nor a base-model column."),
                    )
                    .with_hint("Window fields must be selected aliases or base-model columns."),
                );
            }
        }
    }
}

fn validate_query_references(
    spec: &ReportSpec,
    catalog: &Catalog,
    diagnostics: &mut Vec<ReportDiagnostic>,
) {
    for (index, dataset) in spec.datasets.iter().enumerate() {
        let base_path = format!("datasets[{index}]({})", dataset.dataset_id);
        validate_dataset_references(spec, dataset, &base_path, catalog, diagnostics);
    }
}

/// The full Layer 1-3 pass. Errors block publishing; warnings do not.
#[must_use]
pub fn validate_spec(
    spec: &ReportSpec,
    catalog: &Catalog,
    options: &VerificationOptions<'_>,
) -> Vec<ReportDiagnostic> {
    let mut diagnostics = limits::validate(spec);

    let mut dataset_ids: BTreeSet<&str> = BTreeSet::new();
    for (index, dataset) in spec.datasets.iter().enumerate() {
        if !dataset_ids.insert(dataset.dataset_id.as_str()) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_STRUCTURE,
                    format!("datasets[{index}].dataset_id"),
                    codes::DUPLICATE_DATASET_ID,
                    format!(
                        "Dataset id \"{}\" is used more than once.",
                        dataset.dataset_id
                    ),
                )
                .with_hint("Give every dataset a unique dataset_id."),
            );
        }
    }

    let asset_keys = validate_assets(spec, &mut diagnostics);
    validate_inputs(spec, catalog, &mut diagnostics);
    validate_models(spec, catalog, &mut diagnostics);
    validate_query_references(spec, catalog, &mut diagnostics);

    let mut registry = initial_field_registry(spec);
    let computed_owners = computed_column_owners(spec);
    for (index, transform) in spec.transforms.iter().enumerate() {
        let path = format!("transforms[{index}]");
        for source in transform.source_datasets() {
            if !registry.contains_key(source) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_STRUCTURE,
                        &path,
                        codes::UNKNOWN_TRANSFORM_DATASET,
                        format!(
                            "Transform references unknown dataset \"{source}\". Available datasets and transform outputs: {}.",
                            format_available(registry.keys(), 30)
                        ),
                    )
                    .with_hint(dataset_hint(&registry, &computed_owners, source)),
                );
            }
        }
        if transform.operation == TransformOperation::CompareWithAsset {
            if let Some(asset_key) = transform.asset_key.as_deref() {
                if !asset_keys.contains(asset_key) {
                    diagnostics.push(
                        ReportDiagnostic::error(
                            LAYER_ASSETS,
                            format!("{path}.asset_key"),
                            codes::UNKNOWN_COMPARISON_ASSET,
                            format!(
                                "COMPARE_WITH_ASSET references asset \"{asset_key}\", which is not declared in required_assets."
                            ),
                        )
                        .with_hint("Declare the comparison asset in required_assets[]."),
                    );
                }
            }
        }
        apply_transform_to_registry(transform, &mut registry);
    }

    let mut section_ids: BTreeSet<&str> = BTreeSet::new();
    for (index, section) in spec.sections.iter().enumerate() {
        let path = format!("sections[{index}]({})", section.section_id);
        if !section_ids.insert(section.section_id.as_str()) {
            diagnostics.push(
                ReportDiagnostic::error(
                    LAYER_STRUCTURE,
                    format!("{path}.section_id"),
                    codes::DUPLICATE_SECTION_ID,
                    format!(
                        "Section id \"{}\" is used more than once.",
                        section.section_id
                    ),
                )
                .with_hint("Give every section a unique section_id."),
            );
        }
        if let Some(dataset) = section
            .visibility
            .as_ref()
            .and_then(|visibility| visibility.dataset_id.as_deref())
        {
            if !registry.contains_key(dataset) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_STRUCTURE,
                        format!("{path}.visibility.dataset_id"),
                        codes::UNKNOWN_VISIBILITY_DATASET,
                        format!(
                            "Visibility references unknown dataset \"{dataset}\". Available datasets and transform outputs: {}.",
                            format_available(registry.keys(), 30)
                        ),
                    )
                    .with_hint(format!(
                        "Use a declared dataset_id or a transform output dataset.{}",
                        did_you_mean(closest_match(dataset, registry.keys()))
                    )),
                );
            }
        }
        for (dataset, field, field_path) in section_field_references(section) {
            check_field(
                &registry,
                &computed_owners,
                &dataset,
                &field,
                &field_path,
                &mut diagnostics,
            );
        }
        if section.section_type == SectionType::HtmlTemplate {
            if let Some(template) = section.html_template.as_deref() {
                for token in unsupported_template_tokens(template) {
                    diagnostics.push(
                        ReportDiagnostic::error(
                            LAYER_STRUCTURE,
                            format!("{path}.html_template"),
                            codes::UNSUPPORTED_TEMPLATE_TOKEN,
                            format!("HTML template token \"{{{{{token}}}}}\" is not supported."),
                        )
                        .with_hint(
                            "Report HTML templates support only {{$t.<translation_key>}} and asset://<asset_key>. Use KPI_GRID, DATA_TABLE or CHART for dataset values.",
                        ),
                    );
                }
            }
        }
        if section.section_type == SectionType::ImageBanner {
            if let Some(asset_key) = section.asset_key.as_deref() {
                if !asset_keys.contains(asset_key) {
                    diagnostics.push(
                        ReportDiagnostic::error(
                            LAYER_ASSETS,
                            format!("{path}.asset_key"),
                            codes::UNKNOWN_IMAGE_ASSET,
                            format!("Image banner references undeclared asset \"{asset_key}\"."),
                        )
                        .with_hint("Declare the image in required_assets[]."),
                    );
                }
            }
        }
    }

    validate_chrome(spec, options, &mut diagnostics);
    diagnostics.extend(validate_merchant_scope(spec, catalog));
    validate_suggested_access(spec, catalog, &mut diagnostics);
    diagnostics
}

/// [`validate_spec`] with no chrome registry.
#[must_use]
pub fn validate_spec_defaults(spec: &ReportSpec, catalog: &Catalog) -> Vec<ReportDiagnostic> {
    validate_spec(spec, catalog, &VerificationOptions::default())
}

/// True when at least one diagnostic is an error.
#[must_use]
pub fn has_errors(diagnostics: &[ReportDiagnostic]) -> bool {
    diagnostics.iter().any(ReportDiagnostic::is_error)
}

/// The runtime merchant scope guard (`ReportMerchantScopeViolationError`, code
/// `MERCHANT_SCOPE_VIOLATION`). The merchant API calls this at execution so a legacy row cannot
/// bypass the publish-time check.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct MerchantScopeViolation {
    pub message: String,
}

impl MerchantScopeViolation {
    /// The API error code.
    pub const CODE: &'static str = "MERCHANT_SCOPE_VIOLATION";

    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Verifies that a merchant-facing spec is fully isolated before execution.
///
/// # Errors
/// Returns [`MerchantScopeViolation`] when the scope input is missing/invalid or a
/// merchant-scopable model is not filtered by it.
pub fn verify_merchant_scope(
    spec: &ReportSpec,
    catalog: &Catalog,
) -> Result<(), MerchantScopeViolation> {
    let diagnostics = validate_merchant_scope(spec, catalog);
    match diagnostics.into_iter().find(ReportDiagnostic::is_error) {
        Some(diagnostic) => Err(MerchantScopeViolation::new(diagnostic.message)),
        None => Ok(()),
    }
}

/// Convenience: the diagnostic codes this pass can emit for a spec.
#[must_use]
pub fn diagnostic_codes(diagnostics: &[ReportDiagnostic]) -> Vec<&str> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{CatalogColumn, CatalogModel, Sensitivity};
    use serde_json::json;

    fn catalog() -> Catalog {
        let mut attempts =
            CatalogModel::new("paymentAttempt", "payment_attempts", Domain::Payments);
        for column in ["reference", "total_charged_amount", "merchant_id"] {
            attempts.columns.insert(
                column.to_owned(),
                CatalogColumn::new(column, Sensitivity::Internal),
            );
        }
        attempts.required_authorities = vec!["merchant:read".to_owned()];
        attempts.natural_roles = vec!["OPS".to_owned(), "COMPLIANCE".to_owned()];
        attempts.merchant_scopable = Some(crate::authority::MerchantScopable::new("merchant_id"));

        let mut flows = CatalogModel::new("flows", "flows", Domain::Gateways);
        flows.columns.insert(
            "id".to_owned(),
            CatalogColumn::new("id", Sensitivity::Internal),
        );
        flows.required_authorities = vec!["gateway:read".to_owned()];
        flows.natural_roles = vec!["SECURITY_ADMIN".to_owned()];

        Catalog::new()
            .with_model(attempts)
            .with_model(flows)
            .with_roles(["OPS", "COMPLIANCE"])
            .with_authorities(["merchant:read", "gateway:read"])
            .with_autocomplete_sources([
                "merchants",
                "applications",
                "currencies",
                "payment_links",
                "pos_terminals",
            ])
    }

    fn spec(value: serde_json::Value) -> ReportSpec {
        serde_json::from_value(value).expect("spec fixture")
    }

    fn codes_of(diagnostics: &[ReportDiagnostic]) -> Vec<String> {
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect()
    }

    #[test]
    fn unknown_transform_dataset_points_at_the_compute_column_owner() {
        let spec = spec(json!({
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
            "transforms": [
                {"operation": "COMPUTE_COLUMN", "target_dataset_id": "daily", "output_column": "share", "formula": "PERCENTAGE_SHARE", "left_operand": "volume"},
                {"operation": "COMPUTE_COLUMN", "target_dataset_id": "share", "output_column": "x", "formula": "ADD", "left_operand": "share", "right_operand": "volume"}
            ],
            "sections": [{"section_id": "kpis", "section_type": "KPI_GRID", "cards": [{"dataset_id": "daily", "value_field": "share"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        let unknown = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == codes::UNKNOWN_TRANSFORM_DATASET)
            .expect("unknown transform dataset");
        assert_eq!(unknown.path, "transforms[1]");
        assert!(unknown
            .hint
            .as_deref()
            .unwrap_or_default()
            .contains("output_column on dataset \"daily\""));
    }

    #[test]
    fn unknown_section_field_suggests_the_closest_alias() {
        let spec = spec(json!({
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}, {"alias": "attemptCount", "column": "reference"}]}],
            "sections": [{"section_id": "table", "section_type": "DATA_TABLE", "dataset_id": "daily", "columns": [{"field": "volum", "header_i18n_key": "h"}, {"field": "attemptCount", "header_i18n_key": "h2"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        let unknown = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == codes::UNKNOWN_SECTION_FIELD)
            .expect("unknown field");
        assert!(unknown
            .message
            .contains("Available fields: attemptCount, volume."));
        assert!(unknown
            .hint
            .as_deref()
            .unwrap_or_default()
            .contains("Did you mean \"volume\"?"));
    }

    #[test]
    fn unknown_section_dataset_is_reported() {
        let spec = spec(json!({
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
            "sections": [{"section_id": "table", "section_type": "DATA_TABLE", "dataset_id": "weekly", "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        assert!(codes_of(&diagnostics).contains(&codes::UNKNOWN_SECTION_DATASET.to_owned()));
    }

    #[test]
    fn engine_plumbing_models_are_not_reportable() {
        let spec = spec(json!({
            "datasets": [{"dataset_id": "f", "from_model": "flows", "select": [{"alias": "id", "column": "id"}]}],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "f", "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        let not_reportable = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == codes::MODEL_NOT_REPORTABLE)
            .expect("model not reportable");
        assert!(not_reportable.message.contains("flows"));
    }

    #[test]
    fn html_templates_only_allow_translation_tokens() {
        let spec = spec(json!({
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
            "sections": [{
                "section_id": "note",
                "section_type": "HTML_TEMPLATE",
                "html_template": "<p>{{$t.note.title}} {{volume}} <img src=\"asset://logo\"></p>"
            }]
        }));
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        let tokens: Vec<&ReportDiagnostic> = diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == codes::UNSUPPORTED_TEMPLATE_TOKEN)
            .collect();
        assert_eq!(tokens.len(), 1);
        assert!(tokens[0].message.contains("{{volume}}"));
    }

    #[test]
    fn chrome_specific_code_requires_a_published_code() {
        let spec = spec(json!({
            "page_layout": {"header_mode": "SPECIFIC_CHROME_CODE", "header_chrome_code": "brand-header"},
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "daily", "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }));
        let published = ["other-header"];
        let options = VerificationOptions {
            published_chrome_codes: Some(&published),
        };
        let diagnostics = validate_spec(&spec, &catalog(), &options);
        assert!(codes_of(&diagnostics).contains(&codes::SPECIFIC_CHROME_CODE.to_owned()));

        let published = ["brand-header"];
        let options = VerificationOptions {
            published_chrome_codes: Some(&published),
        };
        assert!(!codes_of(&validate_spec(&spec, &catalog(), &options))
            .contains(&codes::SPECIFIC_CHROME_CODE.to_owned()));
    }

    fn merchant_spec(where_filter: serde_json::Value) -> ReportSpec {
        spec(json!({
            "report": {"code": "merchant-daily", "audience_scope": "MERCHANT_FACING", "merchant_scope_input_key": "merchantId"},
            "inputs": [{"key": "merchantId", "type": "entity_autocomplete", "autocomplete": {"source": "merchants"}}],
            "datasets": [{
                "dataset_id": "daily",
                "from_model": "paymentAttempt",
                "select": [{"alias": "volume", "column": "total_charged_amount"}],
                "where": where_filter
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "daily", "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }))
    }

    #[test]
    fn a_merchant_report_without_the_scope_predicate_is_rejected() {
        let spec = merchant_spec(json!({"kind": "PREDICATE", "column": "reference", "op": "eq"}));
        let diagnostics = validate_merchant_scope(&spec, &catalog());
        assert!(codes_of(&diagnostics).contains(&codes::MERCHANT_SCOPE_VIOLATION.to_owned()));
        let error = verify_merchant_scope(&spec, &catalog()).expect_err("scope violation");
        assert_eq!(MerchantScopeViolation::CODE, "MERCHANT_SCOPE_VIOLATION");
        assert!(error.message.contains("merchant_id"));
    }

    #[test]
    fn the_scope_predicate_must_be_on_every_or_branch() {
        let escaping = merchant_spec(json!({
            "kind": "GROUP",
            "logic": "OR",
            "conditions": [
                {"kind": "PREDICATE", "column": "merchant_id", "op": "eq", "binding": {"source": "INPUT", "input_key": "merchantId"}},
                {"kind": "PREDICATE", "column": "reference", "op": "eq"}
            ]
        }));
        assert!(codes_of(&validate_merchant_scope(&escaping, &catalog()))
            .contains(&codes::MERCHANT_SCOPE_VIOLATION.to_owned()));

        let safe = merchant_spec(json!({
            "kind": "GROUP",
            "logic": "OR",
            "conditions": [
                {"kind": "PREDICATE", "column": "merchant_id", "op": "eq", "binding": {"source": "INPUT", "input_key": "merchantId"}},
                {"kind": "GROUP", "logic": "AND", "conditions": [
                    {"kind": "PREDICATE", "column": "merchant_id", "op": "eq", "binding": {"source": "INPUT", "input_key": "merchantId"}},
                    {"kind": "PREDICATE", "column": "reference", "op": "eq"}
                ]}
            ]
        }));
        assert!(validate_merchant_scope(&safe, &catalog()).is_empty());
        assert!(verify_merchant_scope(&safe, &catalog()).is_ok());
    }

    #[test]
    fn a_merchant_report_needs_the_scope_input() {
        let spec = spec(json!({
            "report": {"code": "merchant-daily", "audience_scope": "MERCHANT_FACING"},
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "daily", "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }));
        let diagnostics = validate_merchant_scope(&spec, &catalog());
        assert_eq!(diagnostics[0].code, codes::MERCHANT_SCOPE_INPUT_MISSING);
    }

    #[test]
    fn suggested_access_conflicts_and_unknown_catalogues_are_reported() {
        let mut value = serde_json::to_value(merchant_spec(json!({
            "kind": "PREDICATE",
            "column": "merchant_id",
            "op": "eq",
            "binding": {"source": "INPUT", "input_key": "merchantId"}
        })))
        .expect("serialises");
        if let Some(object) = value.as_object_mut() {
            object.insert(
                "suggested_access".to_owned(),
                json!({"roles": ["MLRO"], "authorities": ["aml:read"]}),
            );
        }
        let spec: ReportSpec = serde_json::from_value(value).expect("spec");
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        let codes = codes_of(&diagnostics);
        assert!(codes.contains(&codes::UNKNOWN_SUGGESTED_ROLE.to_owned()));
        assert!(codes.contains(&codes::UNKNOWN_SUGGESTED_AUTHORITY.to_owned()));
        assert!(codes.contains(&codes::SUGGESTED_ACCESS_CONFLICT.to_owned()));
        assert!(codes.contains(&codes::SUGGESTED_AUTHORITY_NOT_REQUIRED.to_owned()));
    }

    #[test]
    fn zero_natural_role_intersection_is_a_warning() {
        let mut flows = catalog();
        if let Some(model) = flows.models.get_mut("flows") {
            model.natural_roles = vec!["SECURITY_ADMIN".to_owned()];
        }
        let spec = spec(json!({
            "datasets": [
                {"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]},
                {"dataset_id": "f", "from_model": "flows", "select": [{"alias": "id", "column": "id"}]}
            ],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "daily", "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &flows);
        let zero = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == codes::ZERO_NATURAL_ROLE_INTERSECTION)
            .expect("zero intersection");
        assert_eq!(zero.severity, Severity::Warning);
        assert!(!has_errors(std::slice::from_ref(zero)));
        // The flows dataset is also not reportable, which is an error.
        assert!(has_errors(&diagnostics));
    }

    #[test]
    fn a_clean_back_office_spec_has_no_diagnostics() {
        let spec = spec(json!({
            "report": {"code": "ops-daily", "audience_scope": "BACKOFFICE_INTERNAL"},
            "datasets": [{
                "dataset_id": "daily",
                "from_model": "paymentAttempt",
                "select": [{"alias": "volume", "column": "total_charged_amount"}],
                "where": {"kind": "PREDICATE", "column": "reference", "op": "eq"}
            }],
            "sections": [{"section_id": "table", "section_type": "DATA_TABLE", "subtitle_i18n_key": "s", "dataset_id": "daily", "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &catalog());
        assert!(diagnostics.is_empty(), "unexpected: {diagnostics:?}");
    }

    #[test]
    fn duplicate_ids_and_assets_are_reported() {
        let spec = spec(json!({
            "datasets": [
                {"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]},
                {"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}
            ],
            "required_assets": [
                {"asset_key": "logo", "mime_type": "image/png", "purpose": "VISUAL_IMAGE"},
                {"asset_key": "logo", "mime_type": "text/csv", "purpose": "COMPARISON_BASELINE_DATA"}
            ],
            "sections": [
                {"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "daily", "columns": [{"field": "volume", "header_i18n_key": "h"}]},
                {"section_id": "t", "section_type": "PAGE_BREAK"}
            ]
        }));
        let codes = codes_of(&validate_spec_defaults(&spec, &catalog()));
        assert!(codes.contains(&"DUPLICATE_DATASET_ID".to_owned()));
        assert!(codes.contains(&"DUPLICATE_SECTION_ID".to_owned()));
        assert!(codes.contains(&"DUPLICATE_ASSET_KEY".to_owned()));
    }

    fn reference_catalog() -> Catalog {
        let mut attempts =
            CatalogModel::new("paymentAttempt", "payment_attempts", Domain::Payments);
        for column in [
            CatalogColumn::new("reference", Sensitivity::Internal).with_type("string"),
            CatalogColumn::new("total_charged_amount", Sensitivity::Internal).with_type("decimal"),
            CatalogColumn::new("merchant_id", Sensitivity::Internal).with_type("uuid"),
            CatalogColumn::new("status", Sensitivity::Internal).with_enum("PaymentState"),
            CatalogColumn::new("created_at", Sensitivity::Internal).with_type("datetime"),
            CatalogColumn::new("credential_secret", Sensitivity::ForbiddenSecret)
                .with_type("string"),
        ] {
            attempts.columns.insert(column.name.clone(), column);
        }
        attempts.merchant_scopable = Some(crate::authority::MerchantScopable::new("merchant_id"));
        let mut merchants = CatalogModel::new("merchant", "merchants", Domain::Merchants);
        merchants.columns.insert(
            "id".to_owned(),
            CatalogColumn::new("id", Sensitivity::Internal).with_type("uuid"),
        );
        merchants.columns.insert(
            "trade_name".to_owned(),
            CatalogColumn::new("trade_name", Sensitivity::Public).with_type("string"),
        );
        merchants.merchant_scopable = Some(crate::authority::MerchantScopable::new("merchant_id"));
        attempts = attempts.with_relation(crate::authority::CatalogRelation::new(
            "merchant",
            "merchant",
            "merchant_id",
            "id",
        ));
        Catalog::new()
            .with_model(attempts)
            .with_model(merchants)
            .with_roles(["OPS", "COMPLIANCE"])
            .with_authorities(["merchant:read", "gateway:read"])
            .with_autocomplete_sources(["merchants"])
    }

    #[test]
    fn query_reference_checks_match_the_ts_validator() {
        let spec = spec(json!({
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "from_alias": "a",
                "joins": [
                    {"join_type": "LEFT", "relation_name": "merchant", "target_model": "merchant", "alias": "m"},
                    {"join_type": "LEFT", "relation_name": "merchant", "target_model": "merchant", "alias": "m"},
                    {"join_type": "LEFT", "relation_name": "no_such_relation", "target_model": "merchant", "alias": "n"}
                ],
                "select": [
                    {"alias": "nope", "column": "missing", "table_alias": "a"},
                    {"alias": "secret", "column": "credential_secret"},
                    {"alias": "age", "column": "status", "expression": "AGE_DAYS"},
                    {"alias": "sum", "column": "status", "aggregate": "SUM"},
                    {"alias": "major", "column": "total_charged_amount", "expression": "MINOR_TO_MAJOR_DECIMAL"}
                ],
                "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                    {"kind": "PREDICATE", "column": "missing", "op": "eq"},
                    {"kind": "PREDICATE", "column": "status", "table_alias": "zzz", "op": "eq"},
                    {"kind": "PREDICATE", "column": "created_at", "op": "between",
                     "binding": {"source": "INPUT", "input_key": "from"}},
                    {"kind": "PREDICATE", "column": "reference", "op": "eq",
                     "binding": {"source": "INPUT", "input_key": "unknownInput"}}
                ]},
                "order_by": [{"field": "not_selected"}],
                "window_fields": [{"alias": "w", "window_fn": "ROW_NUMBER", "target_field": "missing"}],
                "having": [{"select_alias": "nope", "op": "gt", "value": 1}]
            }],
            "inputs": [{"key": "from", "type": "date"}],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "nope", "header_i18n_key": "h"}]}]
        }));
        let diagnostics = validate_spec_defaults(&spec, &reference_catalog());
        let found = codes_of(&diagnostics);
        for expected in [
            codes::UNKNOWN_COLUMN,
            codes::FORBIDDEN_SECRET_COLUMN,
            codes::AGE_DAYS_REQUIRES_DATETIME,
            codes::AGGREGATE_REQUIRES_NUMERIC,
            codes::MINOR_TO_MAJOR_REQUIRES_MINOR_COLUMN,
            codes::UNKNOWN_TABLE_ALIAS,
            codes::BETWEEN_REQUIRES_DATERANGE,
            codes::UNKNOWN_INPUT_BINDING,
            codes::DUPLICATE_TABLE_ALIAS,
            codes::INVALID_JOIN_RELATION,
            codes::INVALID_HAVING_ALIAS,
        ] {
            assert!(
                found.iter().any(|code| code == expected),
                "missing {expected}: {diagnostics:?}"
            );
        }
    }

    #[test]
    fn query_safety_requires_the_released_indexed_and_partition_filters() {
        let spec = spec(json!({
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "select": [{"alias": "id", "column": "reference"}]
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        }));
        let found = codes_of(&validate_query_safety(&spec, &reference_catalog()));
        assert!(found.contains(&codes::INDEXED_FILTER_REQUIRED.to_owned()));
        assert!(found.contains(&codes::MANDATORY_PARTITION_FILTER_MISSING.to_owned()));
    }

    #[test]
    fn query_safety_accepts_a_bounded_literal_range() {
        let spec = spec(json!({
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "select": [{"alias": "id", "column": "reference"}],
                "where": {"kind": "PREDICATE", "column": "created_at", "op": "between",
                          "binding": {"source": "LITERAL", "value": ["2026-01-01", "2026-01-10"]}}
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        }));
        assert!(validate_query_safety(&spec, &reference_catalog()).is_empty());
    }

    #[test]
    fn query_safety_rejects_an_unbounded_or_oversized_literal_range() {
        let mut value = json!({
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "select": [{"alias": "id", "column": "reference"}],
                "where": {"kind": "PREDICATE", "column": "created_at", "op": "between",
                          "binding": {"source": "LITERAL", "value": ["2024-01-01", "2025-12-31"]}}
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        });
        let parsed = spec(value.clone());
        let found = codes_of(&validate_query_safety(&parsed, &reference_catalog()));
        assert!(found.contains(&codes::PARTITION_DATE_RANGE_UNBOUNDED.to_owned()));

        value["datasets"][0]["where"] = json!({
            "kind": "GROUP", "logic": "OR", "conditions": [
                {"kind": "PREDICATE", "column": "created_at", "op": "between",
                 "binding": {"source": "LITERAL", "value": ["2026-01-01", "2026-01-10"]}},
                {"kind": "PREDICATE", "column": "reference", "op": "eq"}
            ]
        });
        let parsed = spec(value);
        let found = codes_of(&validate_query_safety(&parsed, &reference_catalog()));
        assert!(found.contains(&codes::MANDATORY_PARTITION_FILTER_MISSING.to_owned()));
    }

    #[test]
    fn query_safety_validates_the_mandatory_input_contract() {
        let parsed = spec(json!({
            "inputs": [{"key": "period", "type": "daterange"}],
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "select": [{"alias": "id", "column": "reference"}],
                "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                    {"kind": "PREDICATE", "column": "created_at", "op": "between",
                     "binding": {"source": "INPUT", "input_key": "period", "omit_if_empty": true}}
                ]}
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        }));
        let found = codes_of(&validate_query_safety(&parsed, &reference_catalog()));
        for expected in [
            codes::MANDATORY_FILTER_OPTIONAL_BINDING,
            codes::MANDATORY_FILTER_INPUT_NOT_REQUIRED,
            codes::PARTITION_DATE_RANGE_UNBOUNDED,
        ] {
            assert!(found.iter().any(|code| code == expected), "{found:?}");
        }

        let safe = spec(json!({
            "inputs": [{
                "key": "period", "type": "daterange", "required": true,
                "validation": {"max_range_days": 180}
            }],
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "select": [{"alias": "id", "column": "reference"}],
                "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                    {"kind": "PREDICATE", "column": "created_at", "op": "gte",
                     "binding": {"source": "INPUT", "input_key": "period", "range_bound": "START"}},
                    {"kind": "PREDICATE", "column": "created_at", "op": "lt",
                     "binding": {"source": "INPUT", "input_key": "period", "range_bound": "END"}}
                ]}
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "id", "header_i18n_key": "h"}]}]
        }));
        assert!(validate_query_safety(&safe, &reference_catalog()).is_empty());
    }

    #[test]
    fn grouped_order_and_window_must_use_aliases_or_grouped_columns() {
        let spec = spec(json!({
            "datasets": [{
                "dataset_id": "d",
                "from_model": "paymentAttempt",
                "select": [
                    {"alias": "status", "column": "status"},
                    {"alias": "volume", "column": "total_charged_amount", "aggregate": "SUM"}
                ],
                "group_by": ["status"],
                "order_by": [{"field": "created_at"}],
                "window_fields": [{"alias": "rank", "window_fn": "RANK", "target_field": "created_at"}]
            }],
            "sections": [{"section_id": "t", "section_type": "DATA_TABLE", "dataset_id": "d",
                          "columns": [{"field": "volume", "header_i18n_key": "h"}]}]
        }));
        let found = codes_of(&validate_spec_defaults(&spec, &reference_catalog()));
        assert!(
            found.contains(&codes::GROUPED_ORDER_BY_REQUIRES_ALIAS.to_owned()),
            "{found:?}"
        );
        assert!(
            found.contains(&codes::GROUPED_WINDOW_REQUIRES_ALIAS.to_owned()),
            "{found:?}"
        );
    }
}
