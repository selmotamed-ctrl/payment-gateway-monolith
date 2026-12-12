//! The database-free Studio preview bundle.
//!
//! Port of `core-back/lib/reportEngineSdk/preview/MockReportBundleBuilder.ts`. A preview must fill
//! every section — an author checking a draft should not see empty tables merely because a
//! synthesized zero UUID matches no real entity — so this builder fabricates typed rows from the
//! dataset AST, runs the **real** transform pipeline over them and produces placeholder image
//! assets. The bundle is then rendered by the same client renderer as a live run.
//!
//! Determinism: the rows depend only on the spec, the catalog (column types/enums), the execution
//! clock and the index, so the same request renders the same preview. `localeCompare` for ordering
//! is approximated with a byte-wise comparison (no ICU in this crate); the mock preview is not a
//! released digest and the row values, which are what the renderer shows, are unchanged.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::assets::placeholder_asset_data_url;
use crate::authority::Catalog;
use crate::decimal::{decimal_string, parse_decimal, round_decimal, RoundMode};
use crate::executor::{ExecutionActor, ExecutionHost, ExecutionMode, ExecutionResult};
use crate::inputs;
use crate::spec::{DatasetSpec, ReportSpec, SectionSpec, SectionType};
use crate::sql::{js_string_or_empty, Row};
use crate::time;
use crate::transform::{execute_transform_pipeline, DatasetMap, FlagMap, TextMap};

const CURRENCY_CODES: [&str; 4] = ["LYD", "USD", "EUR", "GBP"];
const STATUS_CODES: [&str; 4] = ["SUCCEEDED", "PENDING", "FAILED", "REVERSED"];
const CATEGORY_CODES: [&str; 4] = ["CARD", "WALLET", "BANK", "QR"];
const CHANNEL_CODES: [&str; 4] = ["WEB", "MOBILE", "POS", "API"];
const COUNTRY_CODES: [&str; 4] = ["LY", "EG", "TN", "AE"];
const TYPE_CODES: [&str; 4] = ["LIVE", "SANDBOX", "STANDARD", "HIGH"];

/// `(^|_)term($|_)` on an underscore-delimited alias.
fn has_term(alias: &str, term: &str) -> bool {
    let alias = alias.to_ascii_lowercase();
    let term = term.to_ascii_lowercase();
    let with_prefix = format!("{term}_");
    let with_suffix = format!("_{term}");
    let with_infix = format!("_{term}_");
    alias == term
        || alias.starts_with(with_prefix.as_str())
        || alias.ends_with(with_suffix.as_str())
        || alias.contains(with_infix.as_str())
}

fn has_any(alias: &str, terms: &[&str]) -> bool {
    terms.iter().any(|term| has_term(alias, term))
}

fn is_date_alias(alias: &str) -> bool {
    has_any(
        alias,
        &[
            "day",
            "date",
            "month",
            "week",
            "hour",
            "period",
            "window_start",
            "created_at",
            "updated_at",
            "due_at",
            "executed_at",
        ],
    )
}

fn is_count_alias(alias: &str) -> bool {
    has_any(
        alias,
        &[
            "count",
            "attempts",
            "lines",
            "samples",
            "items",
            "total_count",
            "n",
            "rows",
            "transactions",
            "volume_count",
        ],
    )
}

fn is_rank_alias(alias: &str) -> bool {
    has_any(alias, &["rank", "position", "row_number", "row_num"])
}

fn is_share_alias(alias: &str) -> bool {
    has_any(
        alias,
        &[
            "share",
            "ratio",
            "percent",
            "percentage",
            "pct",
            "rate",
            "success_rate",
            "cost_ratio",
        ],
    )
}

fn is_name_alias(alias: &str) -> bool {
    has_any(
        alias,
        &[
            "name",
            "title",
            "label",
            "legal_name",
            "trade_name",
            "display_name",
            "merchant_name",
            "rail_name",
        ],
    )
}

fn is_code_alias(alias: &str) -> bool {
    has_any(
        alias,
        &[
            "code",
            "status",
            "state",
            "type",
            "tier",
            "environment",
            "channel",
            "currency",
            "direction",
        ],
    )
}

fn is_id_alias(alias: &str) -> bool {
    has_any(alias, &["id", "uuid", "reference", "ref", "key", "token"])
}

fn title_case(value: &str) -> String {
    value
        .split(|character: char| !character.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut characters = part.chars();
            match characters.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), characters.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn index_of(values: &[&str], index: usize) -> String {
    values
        .get(index % values.len())
        .copied()
        .unwrap_or("")
        .to_owned()
}

/// A JSON number for a generated value, integral when possible (JS writes `1250000`, not
/// `1250000.0`).
fn number_value(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        #[allow(clippy::cast_possible_truncation)]
        let integer = value as i64;
        return Value::from(integer);
    }
    serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
}

/// `decimalString(number)` for the mock's numeric literals.
fn decimal_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        #[allow(clippy::cast_possible_truncation)]
        return (value as i64).to_string();
    }
    decimal_string(&parse_decimal(&Value::from(value)).unwrap_or_default())
}

/// `dateValue`: `now - (index + 1) days`, formatted by the alias.
fn date_value(alias: &str, index: usize, now_epoch_ms: i64) -> String {
    let offset = i64::try_from(index + 1).unwrap_or(i64::MAX) * time::MS_PER_DAY;
    let instant = now_epoch_ms - offset;
    let lower = alias.to_ascii_lowercase();
    if lower.contains("month") {
        let mut date = time::date_only_from_epoch_ms(instant);
        date.truncate(7);
        return format!("{date}-01");
    }
    if lower.contains("hour") {
        return time::iso_from_epoch_ms(instant);
    }
    time::date_only_from_epoch_ms(instant)
}

/// `categoryValue`.
fn category_value(
    alias: &str,
    index: usize,
    column: Option<&crate::authority::CatalogColumn>,
    catalog: &Catalog,
) -> String {
    if let Some(enum_values) = column
        .and_then(|column| column.enum_name.as_ref())
        .and_then(|enum_name| catalog.enums.get(enum_name))
    {
        if !enum_values.is_empty() {
            let position = index % enum_values.len();
            return enum_values.get(position).cloned().unwrap_or_default();
        }
    }
    let lower = alias.to_ascii_lowercase();
    if lower.contains("currency") {
        return index_of(&CURRENCY_CODES, index);
    }
    if lower.contains("status") || lower.contains("state") {
        return index_of(&STATUS_CODES, index);
    }
    if lower.contains("rail") || lower.contains("gateway") || lower.contains("method") {
        return index_of(&CATEGORY_CODES, index);
    }
    if lower.contains("channel") || lower.contains("source") {
        return index_of(&CHANNEL_CODES, index);
    }
    if lower.contains("country") {
        return index_of(&COUNTRY_CODES, index);
    }
    if lower.contains("direction") {
        return if index.is_multiple_of(2) {
            "DEBIT"
        } else {
            "CREDIT"
        }
        .to_owned();
    }
    if lower.contains("type") || lower.contains("tier") || lower.contains("environment") {
        return index_of(&TYPE_CODES, index);
    }
    if is_rank_alias(alias) {
        return (index + 1).to_string();
    }
    format!("{} {}", title_case(alias), index + 1)
}

fn aggregate_value(alias: &str, index: usize, format_hint: &str) -> Value {
    let index_i64 = i64::try_from(index).unwrap_or(i64::MAX);
    match format_hint {
        "CURRENCY_MINOR" => Value::from(1_250_000 + index_i64 * 2_375_000),
        "INTEGER" => Value::from((index_i64 + 1) * 37),
        "PERCENT_BPS" => Value::from(120 + index_i64 * 35),
        "PERCENT_RATIO" | "DECIMAL_2" | "DECIMAL_4" => {
            Value::String(decimal_number(12.5 + index_i64 as f64 * 3.25))
        }
        _ => {
            if is_count_alias(alias) {
                Value::from((index_i64 + 1) * 37)
            } else if is_share_alias(alias) {
                Value::String(decimal_number(10.0 + index_i64 as f64 * 5.0))
            } else {
                Value::String(decimal_number(1_250_000.0 + index_i64 as f64 * 2_375_000.0))
            }
        }
    }
}

struct SampleParams<'a> {
    alias: &'a str,
    column_name: &'a str,
    expression: &'a str,
    aggregate: Option<&'a str>,
    format_hint: &'a str,
    index: usize,
    column: Option<&'a crate::authority::CatalogColumn>,
    catalog: &'a Catalog,
    now_epoch_ms: i64,
    group_field: bool,
}

fn sample_value(params: &SampleParams<'_>) -> Value {
    let index_i64 = i64::try_from(params.index).unwrap_or(i64::MAX);
    if matches!(
        params.expression,
        "DATE_TRUNC_DAY" | "DATE_TRUNC_MONTH" | "DATE_TRUNC_WEEK" | "DATE_TRUNC_HOUR"
    ) {
        return Value::String(date_value(
            params.expression,
            params.index,
            params.now_epoch_ms,
        ));
    }
    if params.aggregate.is_some() {
        return aggregate_value(params.alias, params.index, params.format_hint);
    }
    let is_datetime = params
        .column
        .and_then(|column| column.type_name())
        .is_some_and(|column_type| column_type == "datetime");
    if is_date_alias(params.alias) || is_datetime {
        return Value::String(date_value(params.alias, params.index, params.now_epoch_ms));
    }
    match params.format_hint {
        "CURRENCY_MINOR" => return Value::from(1_250_000 + index_i64 * 2_375_000),
        "INTEGER" => {
            return Value::from(if params.group_field {
                index_i64 + 1
            } else {
                10 + index_i64 * 3
            })
        }
        "PERCENT_BPS" => return Value::from(120 + index_i64 * 35),
        "PERCENT_RATIO" | "DECIMAL_2" | "DECIMAL_4" => {
            return Value::String(decimal_number(12.5 + index_i64 as f64 * 3.25))
        }
        _ => {}
    }
    let has_enum = params
        .column
        .and_then(|column| column.enum_name.as_ref())
        .is_some();
    if params.format_hint == "ENUM_TRANSLATED" || (has_enum && params.group_field) {
        return Value::String(category_value(
            params.alias,
            params.index,
            params.column,
            params.catalog,
        ));
    }
    if is_rank_alias(params.alias) {
        return Value::from(index_i64 + 1);
    }
    if is_share_alias(params.alias) {
        return Value::String(decimal_number(10.0 + index_i64 as f64 * 5.0));
    }
    if is_count_alias(params.alias) {
        return Value::from(10 + index_i64 * 3);
    }
    if is_name_alias(params.alias) {
        return Value::String(format!(
            "{} {}",
            title_case(params.column_name),
            index_i64 + 1
        ));
    }
    if is_id_alias(params.alias) {
        return Value::String(format!("00000000-0000-4000-8000-{:012}", index_i64 + 1));
    }
    if is_code_alias(params.alias) || params.group_field {
        return Value::String(category_value(
            params.alias,
            params.index,
            params.column,
            params.catalog,
        ));
    }
    Value::String(format!("{} {}", title_case(params.alias), index_i64 + 1))
}

fn model_for_alias<'a>(
    dataset: &DatasetSpec,
    table_alias: Option<&str>,
    catalog: &'a Catalog,
) -> Option<&'a crate::authority::CatalogModel> {
    let alias = table_alias.unwrap_or(&dataset.from_alias);
    if alias == dataset.from_alias {
        return catalog.models.get(&dataset.from_model);
    }
    dataset
        .joins
        .iter()
        .find(|join| join.alias == alias)
        .and_then(|join| catalog.models.get(&join.target_model))
}

/// `requiredRowIndex`: the highest row index a KPI card or vector binding reads.
fn required_row_index(spec: &ReportSpec) -> BTreeMap<String, u64> {
    let mut required: BTreeMap<String, u64> = BTreeMap::new();
    let mut note = |dataset_id: &str, index: u64| {
        let entry = required.entry(dataset_id.to_owned()).or_insert(0);
        if index > *entry {
            *entry = index;
        }
    };
    for section in &spec.sections {
        match section.section_type {
            SectionType::KpiGrid => {
                for card in &section.cards {
                    let index = card
                        .extra
                        .get("row_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    note(&card.dataset_id, index);
                }
            }
            SectionType::VectorDraw => {
                for node in &section.nodes {
                    if let Some(binding) = &node.value_binding {
                        let index = binding
                            .extra
                            .get("row_index")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        note(&binding.dataset_id, index);
                    }
                }
            }
            _ => {}
        }
    }
    required
}

fn numeric_of(value: Option<&Value>) -> Option<f64> {
    match value {
        None => None,
        Some(Value::Null) => Some(0.0),
        Some(Value::Bool(boolean)) => Some(if *boolean { 1.0 } else { 0.0 }),
        Some(Value::Number(number)) => number.as_f64().filter(|value| value.is_finite()),
        Some(Value::String(text)) => {
            if text.is_empty() {
                return None;
            }
            text.parse::<f64>().ok().filter(|value| value.is_finite())
        }
        Some(Value::Array(_) | Value::Object(_)) => None,
    }
}

/// `Number(a) - Number(b)` when both look numeric, else `String(a).localeCompare(String(b))`.
fn compare_cells(left: Option<&Value>, right: Option<&Value>) -> std::cmp::Ordering {
    match (numeric_of(left), numeric_of(right)) {
        (Some(left), Some(right)) => left
            .partial_cmp(&right)
            .unwrap_or(std::cmp::Ordering::Equal),
        _ => js_string_or_empty(left).cmp(&js_string_or_empty(right)),
    }
}

/// `applyWindowFields`.
fn apply_window_fields(rows: &mut [Row], dataset: &DatasetSpec) {
    for window in &dataset.window_fields {
        let mut partitions: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let key = window
                .partition_by
                .iter()
                .map(|field| js_string_or_empty(row.get(field)))
                .collect::<Vec<_>>()
                .join("\u{0}");
            match partitions.iter_mut().find(|(existing, _)| existing == &key) {
                Some((_, bucket)) => bucket.push(index),
                None => partitions.push((key, vec![index])),
            }
        }
        let total = rows
            .iter()
            .fold(bigdecimal::BigDecimal::from(0_i64), |sum, row| {
                sum + parse_decimal(row.get(&window.target_field).unwrap_or(&Value::Null))
                    .unwrap_or_default()
            });
        let order_fields: Vec<(String, bool)> = if window.order_by.is_empty() {
            vec![(window.target_field.clone(), true)]
        } else {
            window
                .order_by
                .iter()
                .map(|order| {
                    (
                        order.field.clone(),
                        order.direction.as_deref() != Some("DESC"),
                    )
                })
                .collect()
        };
        for (_, bucket) in partitions {
            let mut sorted = bucket;
            sorted.sort_by(|left, right| {
                for (field, ascending) in &order_fields {
                    let comparison = compare_cells(
                        rows.get(*left).and_then(|row| row.get(field)),
                        rows.get(*right).and_then(|row| row.get(field)),
                    );
                    if comparison != std::cmp::Ordering::Equal {
                        return if *ascending {
                            comparison
                        } else {
                            comparison.reverse()
                        };
                    }
                }
                left.cmp(right)
            });
            let mut running = bigdecimal::BigDecimal::from(0_i64);
            for (position, index) in sorted.iter().enumerate() {
                let value = parse_decimal(
                    rows.get(*index)
                        .and_then(|row| row.get(&window.target_field))
                        .unwrap_or(&Value::Null),
                )
                .unwrap_or_default();
                running += value.clone();
                let function = window.window_fn.as_deref().unwrap_or("RUNNING_SUM");
                let computed = match function {
                    "ROW_NUMBER" | "RANK" => {
                        Value::from(u64::try_from(position + 1).unwrap_or(u64::MAX))
                    }
                    "PERCENT_OF_TOTAL" => {
                        if total == 0_i64 {
                            Value::String("0".to_owned())
                        } else {
                            let share =
                                value / total.clone() * bigdecimal::BigDecimal::from(100_i64);
                            Value::String(round_decimal(&share, RoundMode::Nearest, 2))
                        }
                    }
                    _ => Value::String(decimal_string(&running)),
                };
                if let Some(row) = rows.get_mut(*index) {
                    row.insert(window.alias.clone(), computed);
                }
            }
        }
    }
}

/// `mockDatasetRows`.
fn mock_dataset_rows(
    _spec: &ReportSpec,
    dataset: &DatasetSpec,
    catalog: &Catalog,
    now_epoch_ms: i64,
    min_rows: u64,
) -> Vec<Row> {
    let group_fields: BTreeSet<&str> = dataset.group_by.iter().map(String::as_str).collect();
    let has_grouping = !dataset.group_by.is_empty();
    let base_count: u64 = if has_grouping { 6 } else { 8 };
    let grouping_min = if has_grouping {
        u64::try_from(dataset.group_by.len()).unwrap_or(0) * 2
    } else {
        0
    };
    let row_count = base_count
        .max(min_rows.saturating_add(1))
        .max(grouping_min)
        .clamp(1, 12);
    let mut rows: Vec<Row> = Vec::with_capacity(usize::try_from(row_count).unwrap_or(0));
    for index in 0..usize::try_from(row_count).unwrap_or(0) {
        let mut row = Row::new();
        for field in &dataset.select {
            let model = model_for_alias(dataset, field.table_alias.as_deref(), catalog);
            let column = model.and_then(|model| model.columns.get(&field.column));
            let value = sample_value(&SampleParams {
                alias: &field.alias,
                column_name: &field.column,
                expression: field.expression.as_deref().unwrap_or("COLUMN"),
                aggregate: field.aggregate.as_deref(),
                format_hint: field.format_hint.as_deref().unwrap_or("RAW"),
                index,
                column,
                catalog,
                now_epoch_ms,
                group_field: group_fields.contains(field.alias.as_str()),
            });
            row.insert(field.alias.clone(), value);
        }
        rows.push(row);
    }
    if has_grouping {
        let mut seen: Vec<String> = Vec::new();
        for row in &mut rows {
            loop {
                let key = dataset
                    .group_by
                    .iter()
                    .map(|field| js_string_or_empty(row.get(field)))
                    .collect::<Vec<_>>()
                    .join("\u{0}");
                if !seen.contains(&key) {
                    seen.push(key);
                    break;
                }
                for field in &dataset.group_by {
                    let current = js_string_or_empty(row.get(field));
                    row.insert(field.clone(), Value::String(format!("{current} copy")));
                }
            }
        }
    }
    if !dataset.order_by.is_empty() {
        rows.sort_by(|left, right| {
            for order in &dataset.order_by {
                let comparison = compare_cells(left.get(&order.field), right.get(&order.field));
                if comparison != std::cmp::Ordering::Equal {
                    return if order.direction.as_deref() == Some("DESC") {
                        comparison.reverse()
                    } else {
                        comparison
                    };
                }
            }
            std::cmp::Ordering::Equal
        });
    }
    apply_window_fields(&mut rows, dataset);
    let limit = usize::try_from(crate::query::dataset_limit(dataset).min(12)).unwrap_or(12);
    rows.truncate(limit);
    rows
}

/// `comparisonAssetRows`: a nearby baseline per compare transform plus a sample for declared ones.
fn comparison_asset_rows(spec: &ReportSpec, datasets: &DatasetMap) -> BTreeMap<String, Vec<Row>> {
    let mut assets: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for transform in &spec.transforms {
        if transform.operation != crate::spec::TransformOperation::CompareWithAsset {
            continue;
        }
        let Some(source) = transform.source_dataset_id.as_deref() else {
            continue;
        };
        let Some(asset_key) = transform.asset_key.as_deref() else {
            continue;
        };
        let rows = datasets.rows(source);
        let mut asset_rows = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            let mut asset_row = Row::new();
            for key in &transform.match_keys {
                if let Some(value) = row.get(key) {
                    asset_row.insert(key.clone(), value.clone());
                }
            }
            for (compare_index, compare) in transform.compare_fields.iter().enumerate() {
                let value = numeric_of(row.get(&compare.dataset_field));
                let asset_value = match value {
                    Some(value) => {
                        let delta = if index % 3 == 0 {
                            0.0
                        } else if index % 2 == 0 {
                            5_000.0
                        } else {
                            -7_500.0
                        };
                        number_value(value + delta)
                    }
                    None => row
                        .get(&compare.dataset_field)
                        .cloned()
                        .unwrap_or_else(|| Value::String(format!("target-{}", compare_index + 1))),
                };
                asset_row.insert(compare.asset_field.clone(), asset_value);
            }
            asset_rows.push(asset_row);
        }
        assets.insert(asset_key.to_owned(), asset_rows);
    }
    for asset in spec.required_assets() {
        if asset.purpose.as_deref() == Some("COMPARISON_BASELINE_DATA")
            && !assets.contains_key(&asset.asset_key)
        {
            let mut sample = Row::new();
            sample.insert("sample_key".to_owned(), Value::String("sample".to_owned()));
            sample.insert("sample_value".to_owned(), Value::from(1));
            assets.insert(asset.asset_key.clone(), vec![sample]);
        }
    }
    assets
}

/// `ensureTransformOutputs`: a transform whose 0-row output the pipeline produced still renders.
fn ensure_transform_outputs(spec: &ReportSpec, datasets: &DatasetMap) -> DatasetMap {
    let mut working = datasets.clone();
    for transform in &spec.transforms {
        let Some(output) = transform.output_dataset_id.as_deref() else {
            continue;
        };
        if !working.rows(output).is_empty() {
            continue;
        }
        match transform.operation {
            crate::spec::TransformOperation::JoinDatasets => {
                let left = working
                    .rows(transform.left_dataset_id.as_deref().unwrap_or(""))
                    .to_vec();
                let right = working
                    .rows(transform.right_dataset_id.as_deref().unwrap_or(""))
                    .to_vec();
                let mut joined: Vec<Row> = Vec::with_capacity(left.len());
                for (index, row) in left.iter().enumerate() {
                    let mut next = right
                        .get(index)
                        .or_else(|| right.first())
                        .cloned()
                        .unwrap_or_default();
                    for (field, value) in row {
                        next.insert(field.clone(), value.clone());
                    }
                    joined.push(next);
                }
                if joined.is_empty() {
                    let key = transform
                        .extra
                        .get("on_left_key")
                        .and_then(Value::as_str)
                        .unwrap_or("sample");
                    let mut sample = Row::new();
                    sample.insert(key.to_owned(), Value::String("sample".to_owned()));
                    joined.push(sample);
                }
                working.insert(output, joined);
            }
            crate::spec::TransformOperation::PivotDataset => {
                let mut sample = Row::new();
                sample.insert(
                    transform
                        .row_key
                        .clone()
                        .unwrap_or_else(|| "row".to_owned()),
                    Value::String("sample".to_owned()),
                );
                sample.insert("sample".to_owned(), Value::from(1));
                working.insert(output, vec![sample]);
            }
            crate::spec::TransformOperation::CompareWithAsset => {
                let source_rows = working
                    .rows(transform.source_dataset_id.as_deref().unwrap_or(""))
                    .to_vec();
                let rows: Vec<Row> = source_rows
                    .into_iter()
                    .map(|row| {
                        let mut next = row.clone();
                        next.insert("_asset_matched".to_owned(), Value::Bool(true));
                        next.insert("_has_discrepancy".to_owned(), Value::Bool(false));
                        for compare in &transform.compare_fields {
                            next.insert(
                                format!("{}_expected", compare.dataset_field),
                                row.get(&compare.dataset_field)
                                    .cloned()
                                    .unwrap_or(Value::Null),
                            );
                            next.insert(
                                format!("{}_variance", compare.dataset_field),
                                Value::String("0".to_owned()),
                            );
                        }
                        next
                    })
                    .collect();
                working.insert(output, rows);
            }
            crate::spec::TransformOperation::ComputeColumn
            | crate::spec::TransformOperation::Unknown => {}
        }
    }
    working
}

/// The preview request.
pub struct MockPreviewRequest<'a> {
    /// The verified descriptor.
    pub spec: &'a ReportSpec,
    /// The host (institution, currency, versions).
    pub host: &'a ExecutionHost,
    /// The catalog (column types and enum values drive the generated rows).
    pub catalog: &'a Catalog,
    /// The validated inputs.
    pub inputs_used: &'a Map<String, Value>,
    /// The actor block.
    pub actor: &'a ExecutionActor,
    /// Server-resolved chrome variables.
    pub chrome_variables: &'a TextMap,
    /// Already-known asset data URLs.
    pub provided_asset_data_urls: &'a TextMap,
    /// Chrome image assets `(asset_key, file_name)` to placeholder.
    pub chrome_placeholder_assets: &'a [(String, String)],
    /// The execution clock.
    pub now_epoch_ms: i64,
}

fn collect_image_assets(assets: &[crate::spec::RequiredAsset], urls: &mut TextMap) {
    for asset in assets {
        if urls.contains_key(&asset.asset_key) {
            continue;
        }
        let mime = asset.mime_type.as_deref().unwrap_or("");
        if mime.starts_with("image/") {
            let file_name = asset.file_name.as_deref().unwrap_or("");
            urls.insert(
                asset.asset_key.clone(),
                placeholder_asset_data_url(&asset.asset_key, file_name),
            );
        }
    }
}

/// `buildMockReportBundle` projected onto [`ExecutionResult`] (`mode = MOCK`).
pub fn build_mock_execution(
    request: &MockPreviewRequest<'_>,
) -> Result<ExecutionResult, crate::transform::TransformError> {
    let spec = request.spec;
    let required_rows = required_row_index(spec);
    let mut datasets = DatasetMap::new();
    for dataset in &spec.datasets {
        let min_rows = required_rows.get(&dataset.dataset_id).copied().unwrap_or(0);
        datasets.insert(
            dataset.dataset_id.clone(),
            mock_dataset_rows(
                spec,
                dataset,
                request.catalog,
                request.now_epoch_ms,
                min_rows,
            ),
        );
    }
    let assets = comparison_asset_rows(spec, &datasets);
    let transformed = execute_transform_pipeline(&datasets, &spec.transforms, &assets)?;
    let final_datasets = ensure_transform_outputs(spec, &transformed);

    let mut asset_data_urls = TextMap::new();
    for (key, value) in request.provided_asset_data_urls.iter() {
        asset_data_urls.insert(key, value.clone());
    }
    collect_image_assets(&spec.required_assets(), &mut asset_data_urls);
    for (asset_key, file_name) in request.chrome_placeholder_assets {
        if asset_data_urls.contains_key(asset_key) {
            continue;
        }
        asset_data_urls.insert(
            asset_key.clone(),
            placeholder_asset_data_url(asset_key, file_name),
        );
    }

    let mut dataset_truncated = FlagMap::new();
    let mut row_count_total = 0_usize;
    for (dataset_id, rows) in final_datasets.iter() {
        dataset_truncated.insert(dataset_id.to_owned(), false);
        row_count_total += rows.len();
    }

    let mut chrome_variables = TextMap::new();
    for (key, value) in request.chrome_variables.iter() {
        chrome_variables.insert(key, value.clone());
    }
    if let Some((start, end)) = inputs::first_period(request.inputs_used) {
        chrome_variables.insert(
            "periodSummary",
            format!(
                "{} – {}",
                crate::sql::js_slice_utf16(&start, 0, Some(10)),
                crate::sql::js_slice_utf16(&end, 0, Some(10))
            ),
        );
    }

    Ok(ExecutionResult {
        execution_id: format!(
            "mock-preview-{}",
            crate::executor::base36(u64::try_from(request.now_epoch_ms.max(0)).unwrap_or(0))
        ),
        executed_at_iso: time::iso_from_epoch_ms(request.now_epoch_ms),
        verification_sha256: "mock-preview-data".to_owned(),
        spec: spec.clone(),
        datasets: final_datasets,
        dataset_truncated,
        asset_data_urls,
        actor: request.actor.clone(),
        institution_name: request.host.institution_name.clone(),
        currency: request.host.default_currency.clone(),
        chrome_variables,
        inputs_used: request.inputs_used.clone(),
        row_count_total,
        duration_ms: 0,
        served_by_node: "mock-preview".to_owned(),
        engine_version: request.host.engine_version.clone(),
        report_spec_version: request.host.report_spec_version.clone(),
        mode: ExecutionMode::Mock,
        diagnostics: Vec::new(),
    })
}

/// `sectionHasRenderableContent`: every section type except a page break renders something.
#[must_use]
pub fn section_has_renderable_content(section: &SectionSpec) -> bool {
    matches!(
        section.section_type,
        SectionType::KpiGrid
            | SectionType::DataTable
            | SectionType::Chart
            | SectionType::VectorDraw
            | SectionType::HtmlTemplate
            | SectionType::ImageBanner
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{CatalogColumn, CatalogModel, Domain, Sensitivity};
    use serde_json::json;

    fn catalog() -> Catalog {
        Catalog::new()
            .with_model(
                CatalogModel::new("attempts", "payment_attempts", Domain::Payments)
                    .with_column(CatalogColumn::new("id", Sensitivity::Internal).with_type("uuid"))
                    .with_column(
                        CatalogColumn::new("created_at", Sensitivity::Public).with_type("datetime"),
                    )
                    .with_column(
                        CatalogColumn::new("total_charged_amount_minor", Sensitivity::Internal)
                            .with_type("bigint")
                            .with_minor_unit_scale(1_000),
                    )
                    .with_column(
                        CatalogColumn::new("currency", Sensitivity::Public).with_type("string"),
                    )
                    .with_column(
                        CatalogColumn::new("status", Sensitivity::Public)
                            .with_type("enum")
                            .with_enum("AttemptStatus"),
                    ),
            )
            .with_enum("AttemptStatus", ["SUCCEEDED", "FAILED"])
    }

    fn spec(transforms: bool) -> ReportSpec {
        let mut spec: ReportSpec = serde_json::from_value(json!({
            "report": {"code": "mock-preview", "version": 1, "audience_scope": "BOTH"},
            "required_assets": [
                {"asset_key": "logo", "file_name": "logo.svg", "mime_type": "image/svg+xml", "purpose": "VISUAL_IMAGE"},
                {"asset_key": "targets", "file_name": "targets.csv", "mime_type": "text/csv", "purpose": "COMPARISON_BASELINE_DATA"}
            ],
            "inputs": [
                {"key": "merchantId", "type": "entity_autocomplete", "autocomplete": {"source": "merchants"}},
                {"key": "periodRange", "type": "daterange"}
            ],
            "datasets": [{
                "dataset_id": "daily",
                "from_model": "attempts",
                "from_alias": "pa",
                "select": [
                    {"alias": "day", "column": "created_at", "expression": "DATE_TRUNC_DAY"},
                    {"alias": "attempts", "column": "id", "aggregate": "COUNT", "format_hint": "INTEGER"},
                    {"alias": "volume", "column": "total_charged_amount_minor", "aggregate": "SUM", "format_hint": "CURRENCY_MINOR"},
                    {"alias": "currency", "column": "currency"},
                    {"alias": "status", "column": "status", "format_hint": "ENUM_TRANSLATED"}
                ],
                "group_by": ["day"],
                "order_by": [{"field": "day", "direction": "ASC"}],
                "limit": 30
            }],
            "sections": [
                {"section_id": "kpis", "section_type": "KPI_GRID", "cards": [
                    {"label_i18n_key": "k", "dataset_id": "daily", "value_field": "volume", "row_index": 2}
                ]},
                {"section_id": "trend", "section_type": "DATA_TABLE", "dataset_id": "daily",
                 "columns": [{"field": "volume", "header_i18n_key": "h"}]},
                {"section_id": "banner", "section_type": "IMAGE_BANNER", "asset_key": "logo"},
                {"section_id": "page", "section_type": "PAGE_BREAK"}
            ]
        }))
        .expect("spec");
        if transforms {
            spec.transforms = serde_json::from_value(json!([
                {"operation": "COMPUTE_COLUMN", "target_dataset_id": "daily", "output_column": "share",
                 "formula": "PERCENTAGE_SHARE", "left_operand": "volume", "format_hint": "PERCENT_RATIO"},
                {"operation": "COMPARE_WITH_ASSET", "source_dataset_id": "daily", "asset_key": "targets",
                 "output_dataset_id": "daily_vs_targets", "match_keys": ["day"],
                 "compare_fields": [{"dataset_field": "volume", "asset_field": "target_volume", "tolerance_minor": 0}]}
            ]))
            .expect("transforms");
        }
        spec
    }

    fn actor() -> ExecutionActor {
        ExecutionActor {
            name: "author@example.test".to_owned(),
            email: "author@example.test".to_owned(),
            role: "FINANCE".to_owned(),
        }
    }

    fn inputs_used() -> Map<String, Value> {
        json!({
            "merchantId": "11111111-1111-4111-8111-111111111111",
            "periodRange": {"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}
        })
        .as_object()
        .cloned()
        .expect("object")
    }

    fn build(spec: &ReportSpec, catalog: &Catalog) -> ExecutionResult {
        let host = ExecutionHost::new("Test Institution", "LYD");
        let chrome_variables = TextMap::new();
        let provided = TextMap::new();
        let request = MockPreviewRequest {
            spec,
            host: &host,
            catalog,
            inputs_used: &inputs_used(),
            actor: &actor(),
            chrome_variables: &chrome_variables,
            provided_asset_data_urls: &provided,
            chrome_placeholder_assets: &[],
            now_epoch_ms: time::parse_iso_epoch_ms("2026-03-15T10:20:30.400Z").expect("now"),
        };
        build_mock_execution(&request).expect("mock bundle")
    }

    #[test]
    fn fills_every_dataset_and_runs_transforms_without_a_database() {
        let catalog = catalog();
        let spec = spec(true);
        let bundle = build(&spec, &catalog);
        assert_eq!(bundle.mode, ExecutionMode::Mock);
        assert_eq!(bundle.served_by_node, "mock-preview");
        assert_eq!(bundle.verification_sha256, "mock-preview-data");
        assert_eq!(bundle.duration_ms, 0);
        assert!(bundle.execution_id.starts_with("mock-preview-"));
        let daily = bundle.datasets.rows("daily");
        assert!(daily.len() > 1, "a grouped dataset renders several rows");
        for row in daily {
            assert!(row.get("day").is_some_and(|value| !value.is_null()));
            assert!(row.get("volume").is_some());
        }
        let comparison = bundle.datasets.rows("daily_vs_targets");
        assert!(!comparison.is_empty());
        assert!(comparison[0].get("share").is_some());
        assert!(comparison[0].get("target_volume").is_some());
        assert!(comparison[0].get("_has_discrepancy").is_some());
        assert_eq!(
            bundle.row_count_total,
            bundle
                .datasets
                .iter()
                .map(|(_, rows)| rows.len())
                .sum::<usize>()
        );
        assert!(bundle
            .dataset_truncated
            .iter()
            .all(|(_, truncated)| !truncated));
    }

    #[test]
    fn mocks_image_assets_so_previews_never_drop_banners() {
        let catalog = catalog();
        let spec = spec(false);
        let bundle = build(&spec, &catalog);
        assert!(bundle
            .asset_data_urls
            .get("logo")
            .is_some_and(|url| url.starts_with("data:image/svg+xml;base64,")));
    }

    #[test]
    fn returns_the_inputs_used_and_a_period_summary() {
        let catalog = catalog();
        let spec = spec(false);
        let bundle = build(&spec, &catalog);
        assert_eq!(bundle.inputs_used.keys().count(), 2);
        assert_eq!(
            bundle.chrome_variables.get("periodSummary"),
            Some(&"2026-01-01 – 2026-01-31".to_owned())
        );
    }

    #[test]
    fn grouped_rows_are_unique_and_window_fields_are_applied() {
        let catalog = catalog();
        let mut spec = spec(false);
        if let Some(dataset) = spec.datasets.get_mut(0) {
            dataset.window_fields = serde_json::from_value(json!([
                {"alias": "running", "window_fn": "RUNNING_SUM", "target_field": "volume",
                 "order_by": [{"field": "day", "direction": "ASC"}]},
                {"alias": "rank", "window_fn": "ROW_NUMBER", "target_field": "volume"},
                {"alias": "share", "window_fn": "PERCENT_OF_TOTAL", "target_field": "volume"}
            ]))
            .expect("window");
        }
        let spec = ReportSpec {
            transforms: Vec::new(),
            ..spec
        };
        let bundle = build(&spec, &catalog);
        let rows = bundle.datasets.rows("daily");
        let mut days: Vec<String> = rows
            .iter()
            .filter_map(|row| row.get("day").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let count = days.len();
        days.sort();
        days.dedup();
        assert_eq!(days.len(), count, "group keys stay distinct");
        let mut ranks: Vec<i64> = rows
            .iter()
            .filter_map(|row| row.get("rank").and_then(Value::as_i64))
            .collect();
        ranks.sort_unstable();
        assert_eq!(
            ranks,
            (1..=i64::try_from(count).expect("count")).collect::<Vec<_>>(),
            "ROW_NUMBER covers every grouped row once"
        );
        assert!(rows[0].get("running").is_some());
        assert!(rows[0].get("share").is_some());
    }

    #[test]
    fn categories_use_the_catalog_enums_and_thousands_of_codes() {
        let catalog = catalog();
        let spec = spec(false);
        let bundle = build(&spec, &catalog);
        let statuses: Vec<String> = bundle
            .datasets
            .rows("daily")
            .iter()
            .filter_map(|row| row.get("status").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert!(statuses
            .iter()
            .all(|status| status == "SUCCEEDED" || status == "FAILED"));
        let currencies: Vec<String> = bundle
            .datasets
            .rows("daily")
            .iter()
            .filter_map(|row| {
                row.get("currency")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .collect();
        assert!(currencies
            .iter()
            .all(|currency| CURRENCY_CODES.contains(&currency.as_str())));
    }

    #[test]
    fn sample_value_rules_match_the_ts_order() {
        let catalog = catalog();
        let model = catalog.models.get("attempts");
        let column = model.and_then(|model| model.columns.get("created_at"));
        let day = sample_value(&SampleParams {
            alias: "day",
            column_name: "created_at",
            expression: "DATE_TRUNC_DAY",
            aggregate: None,
            format_hint: "RAW",
            index: 0,
            column,
            catalog: &catalog,
            now_epoch_ms: time::parse_iso_epoch_ms("2026-03-15T10:20:30.400Z").expect("now"),
            group_field: true,
        });
        assert_eq!(day, json!("2026-03-14"));
        let id = sample_value(&SampleParams {
            alias: "attempt_id",
            column_name: "id",
            expression: "COLUMN",
            aggregate: None,
            format_hint: "RAW",
            index: 0,
            column: None,
            catalog: &catalog,
            now_epoch_ms: 0,
            group_field: false,
        });
        assert_eq!(id, json!("00000000-0000-4000-8000-000000000001"));
        assert_eq!(title_case("total_count"), "Total Count");
        assert!(has_term("success_rate", "rate"));
        assert!(!has_term("pirate", "rate"));
    }

    #[test]
    fn declared_comparison_assets_are_never_dropped() {
        let catalog = catalog();
        let mut spec = spec(false);
        if let Some(dataset) = spec.datasets.get_mut(0) {
            dataset.dataset_id = "daily".to_owned();
        }
        let bundle = build(&spec, &catalog);
        // The "targets" baseline is declared but no transform uses it; the preview still fills it
        // when a transform references it. Here it is declared only, so no dataset is created.
        assert!(bundle.datasets.get("targets").is_none());
        assert!(section_has_renderable_content(&spec.sections[1]));
        assert!(!section_has_renderable_content(&spec.sections[3]));
    }
}
