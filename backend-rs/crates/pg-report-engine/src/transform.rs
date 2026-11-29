//! The deterministic post-query transform pipeline.
//!
//! Port of `core-back/lib/reportEngineSdk/compiler/TransformPipelineExecutor.ts`:
//! `COMPUTE_COLUMN`, `JOIN_DATASETS`, `PIVOT_DATASET` and `COMPARE_WITH_ASSET`, including the
//! remediation fixes A05/A06/A07 of `design/12-reporting/report_engine_remediation_plan.md`:
//! decimal.js arithmetic (never a float), source fields are never overwritten, missing/duplicate
//! asset keys are reported, duplicate join keys cross-product and null keys never match.
//!
//! Fidelity details that are easy to lose:
//! - a row is an insertion-ordered object, and every transform reproduces the JS spread order
//!   (`{...right, ...left}` keeps the right row's key positions and appends the new left keys);
//! - a dataset map preserves insertion order and `insert` replaces in place, like a JS object;
//! - `matchKeyOf` compares `JSON.stringify(String(value))`, so `1` and `"1"` match and `null`
//!   never matches;
//! - `COMPUTE_COLUMN` appends its output to `target_dataset_id` and never creates a dataset;
//! - `PERCENT_OF_TOTAL`-style division results are emitted as plain decimal strings (no exponent),
//!   so values above 2^53 and `0.1 + 0.2` stay exact.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};

use bigdecimal::BigDecimal;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::decimal::{apply_formula, decimal_string, parse_decimal, round_decimal, RoundMode};
use crate::spec::{CompareField, Formula, TransformOperation, TransformSpec};
use crate::sql::{js_string_of, js_string_or_empty, Row};

/// An insertion-ordered string-keyed map (a JS object with non-integer keys).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OrderedMap<V> {
    entries: Vec<(String, V)>,
}

impl<V> OrderedMap<V> {
    /// An empty map.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Inserts a value, keeping the position of an existing key (JS assignment semantics).
    pub fn insert(&mut self, key: impl Into<String>, value: V) -> Option<V> {
        let key = key.into();
        if let Some(index) = self.entries.iter().position(|(name, _)| name == &key) {
            return self
                .entries
                .get_mut(index)
                .map(|(_, existing)| std::mem::replace(existing, value));
        }
        self.entries.push((key, value));
        None
    }

    /// Removes a key, keeping the order of the rest.
    pub fn remove(&mut self, key: &str) -> Option<V> {
        let index = self.entries.iter().position(|(name, _)| name == key)?;
        Some(self.entries.remove(index).1)
    }

    /// Looks a key up.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&V> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// Looks a key up mutably.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// True when the key exists.
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The entries in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value))
    }

    /// The keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Consumes the map into its ordered entries.
    #[must_use]
    pub fn into_entries(self) -> Vec<(String, V)> {
        self.entries
    }

    /// The ordered entries by reference.
    #[must_use]
    pub fn entries(&self) -> &[(String, V)] {
        &self.entries
    }
}

impl<V> FromIterator<(String, V)> for OrderedMap<V> {
    fn from_iter<T: IntoIterator<Item = (String, V)>>(iter: T) -> Self {
        let mut map = Self::new();
        for (key, value) in iter {
            map.insert(key, value);
        }
        map
    }
}

impl<V: Serialize> Serialize for OrderedMap<V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = Map::with_capacity(self.entries.len());
        for (key, value) in &self.entries {
            map.insert(
                key.clone(),
                serde_json::to_value(value).map_err(serde::ser::Error::custom)?,
            );
        }
        map.serialize(serializer)
    }
}

impl<'de, V: serde::de::DeserializeOwned> Deserialize<'de> for OrderedMap<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw: serde_json::Map<String, Value> = serde_json::Map::deserialize(deserializer)?;
        let mut map = Self::new();
        for (key, value) in raw {
            let typed: V = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
            map.insert(key, typed);
        }
        Ok(map)
    }
}

/// `DatasetMap`: dataset id → rows, in insertion order.
pub type DatasetMap = OrderedMap<Vec<Row>>;
/// `Record<string, boolean>` for `datasetTruncated`.
pub type FlagMap = OrderedMap<bool>;
/// `Record<string, string>` for asset data URLs and chrome variables.
pub type TextMap = OrderedMap<String>;

impl DatasetMap {
    /// The rows of a dataset (empty when the dataset does not exist, like `?? []`).
    #[must_use]
    pub fn rows(&self, dataset_id: &str) -> &[Row] {
        self.get(dataset_id).map_or(&[], Vec::as_slice)
    }

    /// The `Record<string, Array<Row>>` JSON the bundle exposes.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut object = Map::with_capacity(self.len());
        for (dataset_id, rows) in self.iter() {
            object.insert(
                dataset_id.to_owned(),
                Value::Array(rows.iter().cloned().map(Value::Object).collect()),
            );
        }
        Value::Object(object)
    }
}

/// A transform failure (the TS schema rejects these at verify time; the executor is defensive).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransformError {
    message: String,
}

impl TransformError {
    /// Builds a failure with a stable `CODE: "detail"` message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// The message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for TransformError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TransformError {}

fn require<'a>(value: Option<&'a String>, field: &str) -> Result<&'a str, TransformError> {
    value
        .map(String::as_str)
        .ok_or_else(|| TransformError::new(format!("INVALID_TRANSFORM: \"{field}\" is required")))
}

/// `matchKeyOf`: `null`/missing never matches; values compare as `JSON.stringify(String(v))`.
#[must_use]
pub fn match_key_of(row: &Row, fields: &[String]) -> Option<String> {
    let mut parts = Vec::with_capacity(fields.len());
    for field in fields {
        let value = row.get(field)?;
        if value.is_null() {
            return None;
        }
        parts.push(js_string_of(value));
    }
    Some(
        parts
            .iter()
            .map(|part| serde_json::to_string(part).unwrap_or_else(|_| String::from("\"\"")))
            .collect::<Vec<_>>()
            .join("\u{0}"),
    )
}

fn decimal_of_cell(row: &Row, field: &str) -> Option<BigDecimal> {
    parse_decimal(row.get(field).unwrap_or(&Value::Null))
}

/// `toDecimalOrNull(row[field] ?? 0)`: a **missing** key or an explicit `null` becomes `0`; an
/// empty string or non-numeric text stays `null`. This is the COMPUTE_COLUMN operand rule (after a
/// `LEFT` join the right-side key is absent, not `null`, and the TS pipeline still computes with
/// `0`).
fn decimal_of_cell_or_zero(row: &Row, field: &str) -> Option<BigDecimal> {
    match row.get(field) {
        None | Some(Value::Null) => Some(BigDecimal::from(0_i64)),
        Some(value) => parse_decimal(value),
    }
}

fn compute_column(working: &mut DatasetMap, step: &TransformSpec) -> Result<(), TransformError> {
    let target = require(step.target_dataset_id.as_ref(), "target_dataset_id")?;
    let output_column = require(step.output_column.as_ref(), "output_column")?;
    let left_operand = require(step.left_operand.as_ref(), "left_operand")?;
    let formula = step.formula.unwrap_or(Formula::Unknown);
    let rows = working.rows(target).to_vec();
    let total_for_share = if formula == Formula::PercentageShare {
        let mut total = BigDecimal::from(0_i64);
        for row in &rows {
            total += decimal_of_cell_or_zero(row, left_operand).unwrap_or_default();
        }
        total
    } else {
        BigDecimal::from(0_i64)
    };

    let mut computed_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let left = decimal_of_cell_or_zero(&row, left_operand);
        let right = match step.right_operand.as_ref() {
            None => Some(BigDecimal::default()),
            Some(Value::String(field)) => decimal_of_cell_or_zero(&row, field),
            Some(other) => parse_decimal(other),
        };
        let mut computed = apply_formula(formula, left.as_ref(), right.as_ref(), &total_for_share);
        if let Some(text) = computed.as_deref() {
            if step.format_hint.as_deref() == Some("INTEGER") {
                if let Some(decimal) = crate::decimal::parse_decimal_str(text) {
                    computed = Some(round_decimal(&decimal, RoundMode::Nearest, 0));
                }
            }
        }
        let mut next = row;
        next.insert(
            output_column.to_owned(),
            computed.map_or(Value::Null, Value::String),
        );
        computed_rows.push(next);
    }
    working.insert(target, computed_rows);
    Ok(())
}

fn join_datasets(working: &mut DatasetMap, step: &TransformSpec) -> Result<(), TransformError> {
    let output = require(step.output_dataset_id.as_ref(), "output_dataset_id")?;
    let left_id = require(step.left_dataset_id.as_ref(), "left_dataset_id")?;
    let right_id = require(step.right_dataset_id.as_ref(), "right_dataset_id")?;
    let on_left_key = step
        .extra
        .get("on_left_key")
        .and_then(Value::as_str)
        .ok_or_else(|| TransformError::new("INVALID_TRANSFORM: \"on_left_key\" is required"))?;
    let on_right_key = step
        .extra
        .get("on_right_key")
        .and_then(Value::as_str)
        .ok_or_else(|| TransformError::new("INVALID_TRANSFORM: \"on_right_key\" is required"))?;
    let join_type = step.join_type_or_default();

    let left_rows = working.rows(left_id).to_vec();
    let right_rows = working.rows(right_id).to_vec();

    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (position, row) in right_rows.iter().enumerate() {
        let Some(key) = match_key_of(row, &[on_right_key.to_owned()]) else {
            continue;
        };
        index.entry(key).or_default().push(position);
    }

    let mut joined: Vec<Row> = Vec::new();
    let mut matched_right = vec![false; right_rows.len()];
    for left in &left_rows {
        let key = match_key_of(left, &[on_left_key.to_owned()]);
        let matches = key.as_ref().and_then(|key| index.get(key));
        match matches {
            Some(positions) if !positions.is_empty() => {
                for position in positions {
                    if let Some(mark) = matched_right.get_mut(*position) {
                        *mark = true;
                    }
                    if let Some(right) = right_rows.get(*position) {
                        let mut row = right.clone();
                        for (field, value) in left {
                            row.insert(field.clone(), value.clone());
                        }
                        joined.push(row);
                    }
                }
            }
            _ => {
                if join_type == "LEFT" || join_type == "FULL" {
                    joined.push(left.clone());
                }
            }
        }
    }

    if join_type == "FULL" {
        for (position, row) in right_rows.iter().enumerate() {
            if matched_right.get(position).copied().unwrap_or(false) {
                continue;
            }
            joined.push(row.clone());
        }
    }

    working.insert(output, joined);
    Ok(())
}

fn pivot_dataset(working: &mut DatasetMap, step: &TransformSpec) -> Result<(), TransformError> {
    let source = require(step.source_dataset_id.as_ref(), "source_dataset_id")?;
    let output = require(step.output_dataset_id.as_ref(), "output_dataset_id")?;
    let row_key = require(step.row_key.as_ref(), "row_key")?;
    let column_key = require(step.column_key.as_ref(), "column_key")?;
    let value_key = require(step.value_key.as_ref(), "value_key")?;
    let aggregation = step.aggregation.as_deref().unwrap_or("SUM");
    let rows = working.rows(source).to_vec();

    let mut order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, Row> = HashMap::new();
    let mut sums: HashMap<String, HashMap<String, BigDecimal>> = HashMap::new();

    for row in &rows {
        let r_key = js_string_or_empty(row.get(row_key));
        let c_key = js_string_or_empty(row.get(column_key));
        if let std::collections::hash_map::Entry::Vacant(entry) = grouped.entry(r_key.clone()) {
            order.push(r_key.clone());
            let mut current = Row::new();
            current.insert(
                row_key.to_owned(),
                row.get(row_key).cloned().unwrap_or(Value::Null),
            );
            entry.insert(current);
        }
        let Some(current) = grouped.get_mut(&r_key) else {
            continue;
        };
        match aggregation {
            "SUM" => {
                let entry = sums.entry(r_key.clone()).or_default();
                let next = entry.get(&c_key).cloned().unwrap_or_default()
                    + decimal_of_cell(row, value_key).unwrap_or_default();
                entry.insert(c_key.clone(), next.clone());
                current.insert(c_key, Value::String(decimal_string(&next)));
            }
            "COUNT" => {
                let next = current.get(&c_key).and_then(Value::as_i64).unwrap_or(0) + 1;
                current.insert(c_key, Value::from(next));
            }
            _ => {
                if !current.contains_key(&c_key) {
                    current.insert(c_key, row.get(value_key).cloned().unwrap_or(Value::Null));
                }
            }
        }
    }

    let pivoted: Vec<Row> = order
        .into_iter()
        .filter_map(|key| grouped.remove(&key))
        .collect();
    working.insert(output, pivoted);
    Ok(())
}

#[derive(Debug, Clone)]
struct AssetEntry {
    row: Row,
    count: usize,
}

fn tolerance_of(field: &CompareField) -> BigDecimal {
    field
        .tolerance_minor
        .as_ref()
        .and_then(parse_decimal)
        .unwrap_or_default()
}

fn compare_with_asset(
    working: &mut DatasetMap,
    step: &TransformSpec,
    comparison_assets: &BTreeMap<String, Vec<Row>>,
) -> Result<(), TransformError> {
    let source = require(step.source_dataset_id.as_ref(), "source_dataset_id")?;
    let output = require(step.output_dataset_id.as_ref(), "output_dataset_id")?;
    let asset_key = require(step.asset_key.as_ref(), "asset_key")?;
    if step.match_keys.is_empty() {
        return Err(TransformError::new(
            "INVALID_TRANSFORM: \"match_keys\" is required",
        ));
    }
    let source_rows = working.rows(source).to_vec();
    let asset_rows = comparison_assets
        .get(asset_key)
        .cloned()
        .unwrap_or_default();

    let mut asset_order: Vec<String> = Vec::new();
    let mut asset_index: HashMap<String, usize> = HashMap::new();
    let mut asset_entries: Vec<AssetEntry> = Vec::new();
    for row in &asset_rows {
        let Some(key) = match_key_of(row, &step.match_keys) else {
            continue;
        };
        match asset_index.get(&key).copied() {
            Some(position) => {
                if let Some(entry) = asset_entries.get_mut(position) {
                    entry.count += 1;
                }
            }
            None => {
                asset_index.insert(key.clone(), asset_entries.len());
                asset_order.push(key);
                asset_entries.push(AssetEntry {
                    row: row.clone(),
                    count: 1,
                });
            }
        }
    }
    let mut source_field_names: Vec<String> = Vec::new();
    for row in &source_rows {
        for field in row.keys() {
            if !source_field_names.contains(field) {
                source_field_names.push(field.clone());
            }
        }
    }
    let mut matched_asset_keys: Vec<String> = Vec::new();

    let compare_row = |base: &Row, live: Option<&Row>, asset: Option<&AssetEntry>| -> Row {
        let mut out = base.clone();
        out.insert("_asset_matched".to_owned(), Value::Bool(asset.is_some()));
        out.insert("_missing_in_live".to_owned(), Value::Bool(live.is_none()));
        out.insert(
            "_duplicate_asset_key".to_owned(),
            Value::Bool(asset.is_some_and(|entry| entry.count > 1)),
        );
        out.insert(
            "_has_discrepancy".to_owned(),
            Value::Bool(
                asset.is_none() || live.is_none() || asset.is_some_and(|entry| entry.count > 1),
            ),
        );

        for compare in &step.compare_fields {
            let actual_raw = live
                .and_then(|row| row.get(&compare.dataset_field))
                .cloned();
            let expected_raw = asset
                .and_then(|entry| entry.row.get(&compare.asset_field))
                .cloned()
                .unwrap_or(Value::Null);
            // TS: `toDecimalOrNull(actualRaw ?? 0)`; a present null also becomes 0, while a
            // non-numeric string stays null (no coercion).
            let zero = || Value::from(0_i64);
            let actual_source =
                actual_raw
                    .clone()
                    .map(|value| if value.is_null() { zero() } else { value });
            let actual = if live.is_some() {
                parse_decimal(&actual_source.unwrap_or_else(zero))
            } else {
                None
            };
            let expected_source = if expected_raw.is_null() {
                zero()
            } else {
                expected_raw.clone()
            };
            let expected = if asset.is_some() {
                parse_decimal(&expected_source)
            } else {
                None
            };
            let tolerance = tolerance_of(compare);

            let (variance, out_of_tolerance) = match (actual.as_ref(), expected.as_ref()) {
                (Some(actual), Some(expected)) => {
                    let delta = actual.clone() - expected.clone();
                    (Some(decimal_string(&delta)), delta.abs() > tolerance)
                }
                _ => {
                    if live.is_none() {
                        if let Some(expected) = expected.as_ref() {
                            (Some(decimal_string(&(-expected.clone()))), true)
                        } else {
                            let mismatch = asset.is_none()
                                || live.is_none()
                                || js_string_or_empty(Some(
                                    &actual_raw.clone().unwrap_or(Value::Null),
                                )) != js_string_or_empty(Some(&expected_raw));
                            (None, mismatch)
                        }
                    } else {
                        let mismatch = asset.is_none()
                            || js_string_or_empty(Some(&actual_raw.clone().unwrap_or(Value::Null)))
                                != js_string_or_empty(Some(&expected_raw));
                        (None, mismatch)
                    }
                }
            };

            let expected_value = match expected.as_ref() {
                Some(decimal) => Value::String(decimal_string(decimal)),
                None => expected_raw.clone(),
            };
            if !source_field_names.contains(&compare.asset_field)
                && !out.contains_key(&compare.asset_field)
            {
                out.insert(compare.asset_field.clone(), expected_raw.clone());
            }
            if let Some(output_field) = compare.output_field.as_ref() {
                if !source_field_names.contains(output_field) {
                    out.insert(output_field.clone(), expected_value.clone());
                }
            }
            out.insert(
                format!("{}_expected", compare.dataset_field),
                if asset.is_some() {
                    expected_value
                } else {
                    Value::Null
                },
            );
            out.insert(
                format!("{}_variance", compare.dataset_field),
                variance.map_or(Value::Null, Value::String),
            );
            if out_of_tolerance {
                out.insert("_has_discrepancy".to_owned(), Value::Bool(true));
            }
        }
        out
    };

    let mut output_rows: Vec<Row> = Vec::with_capacity(source_rows.len() + asset_entries.len());
    for row in &source_rows {
        let key = match_key_of(row, &step.match_keys);
        let asset = key
            .as_ref()
            .and_then(|key| asset_index.get(key))
            .and_then(|position| asset_entries.get(*position));
        if asset.is_some() {
            matched_asset_keys.extend(key);
        }
        output_rows.push(compare_row(row, Some(row), asset));
    }
    for (key, asset) in asset_order.iter().zip(asset_entries.iter()) {
        if matched_asset_keys.contains(key) {
            continue;
        }
        let mut base = Row::new();
        for match_key in &step.match_keys {
            base.insert(
                match_key.clone(),
                asset.row.get(match_key).cloned().unwrap_or(Value::Null),
            );
        }
        output_rows.push(compare_row(&base, None, Some(asset)));
    }

    working.insert(output, output_rows);
    Ok(())
}

/// `executeTransformPipeline`.
pub fn execute_transform_pipeline(
    datasets: &DatasetMap,
    transforms: &[TransformSpec],
    comparison_assets: &BTreeMap<String, Vec<Row>>,
) -> Result<DatasetMap, TransformError> {
    let mut working = datasets.clone();
    for step in transforms {
        match step.operation {
            TransformOperation::ComputeColumn => compute_column(&mut working, step)?,
            TransformOperation::JoinDatasets => join_datasets(&mut working, step)?,
            TransformOperation::PivotDataset => pivot_dataset(&mut working, step)?,
            TransformOperation::CompareWithAsset => {
                compare_with_asset(&mut working, step, comparison_assets)?
            }
            TransformOperation::Unknown => {
                return Err(TransformError::new("INVALID_TRANSFORM: unknown operation"))
            }
        }
    }
    Ok(working)
}

/// The row count of every dataset (`rowCountTotal` before transforms, list length after).
#[must_use]
pub fn total_rows(datasets: &DatasetMap) -> usize {
    datasets.iter().map(|(_, rows)| rows.len()).sum()
}

impl TransformSpec {
    fn join_type_or_default(&self) -> &str {
        match self.extra.get("join_type").and_then(Value::as_str) {
            Some("LEFT") => "LEFT",
            Some("FULL") => "FULL",
            Some("INNER") => "INNER",
            _ => "INNER",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows(value: Value) -> Vec<Row> {
        serde_json::from_value(value).expect("rows fixture")
    }

    fn dataset_map(value: Value) -> DatasetMap {
        serde_json::from_value(value).expect("dataset map fixture")
    }

    fn transforms(value: Value) -> Vec<TransformSpec> {
        serde_json::from_value(value).expect("transform fixture")
    }

    const NULL: Value = Value::Null;

    fn cell<'a>(map: &'a DatasetMap, dataset: &str, row: usize, field: &str) -> &'a Value {
        map.rows(dataset)
            .get(row)
            .and_then(|row| row.get(field))
            .unwrap_or(&NULL)
    }

    #[test]
    fn compute_column_and_percentage_share_run_deterministically() {
        let datasets = dataset_map(json!({"totals": [{"currency": "LYD", "total": "1000"}]}));
        let steps = transforms(json!([
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "totals", "output_column": "fee",
             "formula": "MULTIPLY", "left_operand": "total", "right_operand": 0.01,
             "format_hint": "CURRENCY_MINOR"},
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "totals", "output_column": "share",
             "formula": "PERCENTAGE_SHARE", "left_operand": "total", "format_hint": "PERCENT_RATIO"}
        ]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "totals", 0, "fee"), &json!("10"));
        assert_eq!(cell(&result, "totals", 0, "share"), &json!("100"));
    }

    #[test]
    fn compute_column_integer_rounds_half_up_and_keeps_nulls() {
        let datasets = dataset_map(json!({"rows": [
            {"a": "10.5", "b": "1"},
            {"a": "abc", "b": "1"},
            {"a": "2", "b": "0"}
        ]}));
        let steps = transforms(json!([
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "rows", "output_column": "sum",
             "formula": "ADD", "left_operand": "a", "right_operand": "b", "format_hint": "INTEGER"},
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "rows", "output_column": "ratio",
             "formula": "SAFE_DIVIDE", "left_operand": "a", "right_operand": "b"}
        ]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "rows", 0, "sum"), &json!("12"));
        assert_eq!(cell(&result, "rows", 1, "sum"), &Value::Null);
        assert_eq!(cell(&result, "rows", 0, "ratio"), &json!("10.5"));
        assert_eq!(cell(&result, "rows", 2, "ratio"), &json!("0"));
    }

    #[test]
    fn compute_column_treats_missing_and_null_operands_as_zero() {
        // TS: `toDecimalOrNull(row[operand] ?? 0)`. A missing key (a LEFT-join row) and an
        // explicit null are 0; an empty string or non-numeric text stays null.
        let datasets = dataset_map(json!({"rows": [
            {"a": "10"},
            {"a": "10", "b": null},
            {"a": null, "b": "5"},
            {"a": "", "b": "5"},
            {"b": "50"},
            {"a": "50"}
        ]}));
        let steps = transforms(json!([
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "rows", "output_column": "sum",
             "formula": "ADD", "left_operand": "a", "right_operand": "b"},
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "rows", "output_column": "share",
             "formula": "PERCENTAGE_SHARE", "left_operand": "a"}
        ]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "rows", 0, "sum"), &json!("10"));
        assert_eq!(cell(&result, "rows", 1, "sum"), &json!("10"));
        assert_eq!(cell(&result, "rows", 2, "sum"), &json!("5"));
        assert_eq!(cell(&result, "rows", 3, "sum"), &Value::Null);
        // The share total is 10 + 10 + 0 + 0 + 0 + 50 = 70 (a missing operand contributes 0).
        assert_eq!(cell(&result, "rows", 4, "share"), &json!("0"));
        assert_eq!(cell(&result, "rows", 5, "share"), &json!("71.4285714286"));
    }

    #[test]
    fn compute_after_a_left_join_uses_zero_for_the_absent_right_field() {
        let datasets = dataset_map(json!({
            "left": [{"id": "1", "base": "100"}],
            "right": [{"id": "2", "extra": "7"}]
        }));
        let steps = transforms(json!([
            {"operation": "JOIN_DATASETS", "output_dataset_id": "joined",
             "left_dataset_id": "left", "right_dataset_id": "right",
             "join_type": "LEFT", "on_left_key": "id", "on_right_key": "id"},
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "joined", "output_column": "total",
             "formula": "ADD", "left_operand": "base", "right_operand": "extra"}
        ]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        // `{...left}` has no `extra` key at all, not an explicit null.
        assert!(result.rows("joined")[0].get("extra").is_none());
        assert_eq!(cell(&result, "joined", 0, "total"), &json!("100"));
    }

    #[test]
    fn compare_with_asset_reports_matches_variance_and_discrepancies() {
        let datasets = dataset_map(json!({"totals": [
            {"currency": "LYD", "total": 1000},
            {"currency": "USD", "total": 500}
        ]}));
        let steps = transforms(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "totals",
            "asset_key": "baseline",
            "output_dataset_id": "comparison",
            "match_keys": ["currency"],
            "compare_fields": [{"dataset_field": "total", "asset_field": "total", "tolerance_minor": 0}]
        }]));
        let mut assets = BTreeMap::new();
        assets.insert(
            "baseline".to_owned(),
            rows(json!([{"currency": "LYD", "total": 1000}, {"currency": "USD", "total": 450}])),
        );
        let result = execute_transform_pipeline(&datasets, &steps, &assets).expect("pipeline");
        assert_eq!(
            cell(&result, "comparison", 0, "_asset_matched"),
            &json!(true)
        );
        assert_eq!(
            cell(&result, "comparison", 0, "_has_discrepancy"),
            &json!(false)
        );
        assert_eq!(
            cell(&result, "comparison", 1, "_has_discrepancy"),
            &json!(true)
        );
        assert_eq!(
            cell(&result, "comparison", 1, "total_variance"),
            &json!("50")
        );
        assert_eq!(cell(&result, "comparison", 1, "total"), &json!(500));
    }

    #[test]
    fn compare_with_asset_emits_output_field_asset_field_expected_and_variance() {
        let datasets = dataset_map(json!({"source": [{"rail_code": "LYD", "volume": 100}]}));
        let steps = transforms(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "source",
            "asset_key": "targets",
            "output_dataset_id": "comparison",
            "match_keys": ["rail_code"],
            "compare_fields": [{
                "dataset_field": "volume", "asset_field": "target_volume",
                "output_field": "volume_vs_target", "tolerance_minor": 0
            }]
        }]));
        let mut assets = BTreeMap::new();
        assets.insert(
            "targets".to_owned(),
            rows(json!([{"rail_code": "LYD", "target_volume": 90}])),
        );
        let result = execute_transform_pipeline(&datasets, &steps, &assets).expect("pipeline");
        assert_eq!(cell(&result, "comparison", 0, "volume"), &json!(100));
        assert_eq!(cell(&result, "comparison", 0, "target_volume"), &json!(90));
        assert_eq!(
            cell(&result, "comparison", 0, "volume_vs_target"),
            &json!("90")
        );
        assert_eq!(
            cell(&result, "comparison", 0, "volume_expected"),
            &json!("90")
        );
        assert_eq!(
            cell(&result, "comparison", 0, "volume_variance"),
            &json!("10")
        );
        assert_eq!(
            cell(&result, "comparison", 0, "_asset_matched"),
            &json!(true)
        );
        assert_eq!(
            cell(&result, "comparison", 0, "_has_discrepancy"),
            &json!(true)
        );

        let without_output_field = transforms(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "source",
            "asset_key": "targets",
            "output_dataset_id": "comparison",
            "match_keys": ["rail_code"],
            "compare_fields": [{"dataset_field": "volume", "asset_field": "target_volume", "tolerance_minor": 0}]
        }]));
        let result = execute_transform_pipeline(&datasets, &without_output_field, &assets)
            .expect("pipeline");
        assert_eq!(cell(&result, "comparison", 0, "target_volume"), &json!(90));
        assert_eq!(
            cell(&result, "comparison", 0, "volume_expected"),
            &json!("90")
        );
        assert_eq!(
            cell(&result, "comparison", 0, "volume_variance"),
            &json!("10")
        );
        assert!(result.rows("comparison")[0]
            .get("volume_vs_target")
            .is_none());
    }

    #[test]
    fn comparison_never_overwrites_source_fields_and_flags_missing_and_duplicate_keys() {
        let datasets = dataset_map(json!({"source": [
            {"code": "LYD", "volume": "100.1"},
            {"code": "USD", "volume": "50"}
        ]}));
        let steps = transforms(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "source",
            "asset_key": "baseline",
            "output_dataset_id": "comparison",
            "match_keys": ["code"],
            "compare_fields": [{"dataset_field": "volume", "asset_field": "volume", "tolerance_minor": 0}]
        }]));
        let mut assets = BTreeMap::new();
        assets.insert(
            "baseline".to_owned(),
            rows(json!([
                {"code": "LYD", "volume": "100.1"},
                {"code": "EUR", "volume": "7"},
                {"code": "EUR", "volume": "8"}
            ])),
        );
        let result = execute_transform_pipeline(&datasets, &steps, &assets).expect("pipeline");
        let lyd = result
            .rows("comparison")
            .iter()
            .find(|row| row.get("code") == Some(&json!("LYD")))
            .expect("LYD row");
        assert_eq!(lyd.get("volume"), Some(&json!("100.1")));
        assert_eq!(lyd.get("volume_expected"), Some(&json!("100.1")));
        assert_eq!(lyd.get("_has_discrepancy"), Some(&json!(false)));
        let missing = result
            .rows("comparison")
            .iter()
            .find(|row| {
                row.get("code") == Some(&json!("EUR"))
                    && row.get("_missing_in_live") == Some(&json!(true))
            })
            .expect("missing asset row");
        assert_eq!(missing.get("_duplicate_asset_key"), Some(&json!(true)));
        assert_eq!(missing.get("_has_discrepancy"), Some(&json!(true)));
        assert_eq!(missing.get("_asset_matched"), Some(&json!(true)));
        assert_eq!(missing.get("volume_expected"), Some(&json!("7")));
        assert_eq!(missing.get("volume_variance"), Some(&json!("-7")));
    }

    #[test]
    fn join_datasets_cross_products_duplicates_and_never_matches_nulls() {
        let datasets = dataset_map(json!({
            "left": [{"id": "1", "name": "A"}, {"id": null, "name": "N"}],
            "right": [{"id": "1", "amount": 10}, {"id": "1", "amount": 20}, {"id": null, "amount": 99}]
        }));
        let inner = transforms(json!([{
            "operation": "JOIN_DATASETS",
            "output_dataset_id": "joined",
            "left_dataset_id": "left",
            "right_dataset_id": "right",
            "join_type": "INNER",
            "on_left_key": "id",
            "on_right_key": "id"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &inner, &BTreeMap::new()).expect("pipeline");
        assert_eq!(result.rows("joined").len(), 2);
        let mut amounts: Vec<i64> = result
            .rows("joined")
            .iter()
            .filter_map(|row| row.get("amount").and_then(Value::as_i64))
            .collect();
        amounts.sort_unstable();
        assert_eq!(amounts, vec![10, 20]);
        assert_eq!(cell(&result, "joined", 0, "name"), &json!("A"));

        let full = transforms(json!([{
            "operation": "JOIN_DATASETS",
            "output_dataset_id": "joined",
            "left_dataset_id": "left",
            "right_dataset_id": "right",
            "join_type": "FULL",
            "on_left_key": "id",
            "on_right_key": "id"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &full, &BTreeMap::new()).expect("pipeline");
        // 2 matched left rows + the unmatched null-key left row + the unmatched null-key right row.
        assert_eq!(result.rows("joined").len(), 4);
    }

    #[test]
    fn join_spread_order_is_right_then_left() {
        let datasets = dataset_map(json!({
            "left": [{"id": "1", "amount": 5}],
            "right": [{"id": "1", "amount": 10}]
        }));
        let steps = transforms(json!([{
            "operation": "JOIN_DATASETS",
            "output_dataset_id": "joined",
            "left_dataset_id": "left",
            "right_dataset_id": "right",
            "join_type": "INNER",
            "on_left_key": "id",
            "on_right_key": "id"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        let row = &result.rows("joined")[0];
        // The right row's key positions come first, and the left value wins.
        let keys: Vec<&str> = row.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["id", "amount"]);
        assert_eq!(row.get("amount"), Some(&json!(5)));
    }

    #[test]
    fn pivot_dataset_sum_count_and_first() {
        let datasets = dataset_map(json!({"rows": [
            {"day": "2026-01-01", "kind": "DEBIT", "amount": 10},
            {"day": "2026-01-01", "kind": "CREDIT", "amount": 3},
            {"day": "2026-01-02", "kind": "DEBIT", "amount": "0.2"}
        ]}));
        let sum = transforms(json!([{
            "operation": "PIVOT_DATASET", "source_dataset_id": "rows", "output_dataset_id": "pivot",
            "row_key": "day", "column_key": "kind", "value_key": "amount", "aggregation": "SUM"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &sum, &BTreeMap::new()).expect("pipeline");
        assert_eq!(
            result.rows("pivot")[0],
            rows(json!([{"day": "2026-01-01", "DEBIT": "10", "CREDIT": "3"}]))[0]
        );
        assert_eq!(cell(&result, "pivot", 1, "DEBIT"), &json!("0.2"));

        let count = transforms(json!([{
            "operation": "PIVOT_DATASET", "source_dataset_id": "rows", "output_dataset_id": "pivot",
            "row_key": "day", "column_key": "kind", "value_key": "amount", "aggregation": "COUNT"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &count, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "pivot", 0, "DEBIT"), &json!(1));
        assert_eq!(cell(&result, "pivot", 0, "CREDIT"), &json!(1));

        let first = transforms(json!([{
            "operation": "PIVOT_DATASET", "source_dataset_id": "rows", "output_dataset_id": "pivot",
            "row_key": "day", "column_key": "kind", "value_key": "amount", "aggregation": "FIRST"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &first, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "pivot", 0, "DEBIT"), &json!(10));
    }

    #[test]
    fn decimal_arithmetic_is_exact_above_2_53_and_for_point_one_plus_point_two() {
        let datasets =
            dataset_map(json!({"rows": [{"a": "0.1", "b": "0.2", "big": "9007199254740993"}]}));
        let steps = transforms(json!([
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "rows", "output_column": "sum",
             "formula": "ADD", "left_operand": "a", "right_operand": "b", "format_hint": "RAW"},
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "rows", "output_column": "big_plus_one",
             "formula": "ADD", "left_operand": "big", "right_operand": 1, "format_hint": "RAW"}
        ]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "rows", 0, "sum"), &json!("0.3"));
        assert_eq!(
            cell(&result, "rows", 0, "big_plus_one"),
            &json!("9007199254740994")
        );
    }

    #[test]
    fn csv_cells_keep_leading_zeros() {
        let csv = "code,amount\n0012,1\n";
        let parsed = crate::assets::parse_csv_rows(csv).expect("csv");
        let asset_rows: Vec<Row> = parsed
            .iter()
            .map(crate::assets::string_row_to_row)
            .collect();
        let datasets = dataset_map(json!({"source": [{"code": "0012", "amount": "1"}]}));
        let steps = transforms(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "source",
            "asset_key": "baseline",
            "output_dataset_id": "comparison",
            "match_keys": ["code"],
            "compare_fields": [{"dataset_field": "amount", "asset_field": "amount", "tolerance_minor": 0}]
        }]));
        let mut assets = BTreeMap::new();
        assets.insert("baseline".to_owned(), asset_rows);
        let result = execute_transform_pipeline(&datasets, &steps, &assets).expect("pipeline");
        assert_eq!(
            cell(&result, "comparison", 0, "_asset_matched"),
            &json!(true)
        );
        assert_eq!(
            cell(&result, "comparison", 0, "_has_discrepancy"),
            &json!(false)
        );
    }

    #[test]
    fn tolerance_and_text_comparison_follow_compare_row() {
        let datasets = dataset_map(json!({"source": [
            {"code": "A", "value": "100", "currency": "LYD"},
            {"code": "B", "value": "100", "currency": "USD"}
        ]}));
        let steps = transforms(json!([{
            "operation": "COMPARE_WITH_ASSET",
            "source_dataset_id": "source",
            "asset_key": "baseline",
            "output_dataset_id": "comparison",
            "match_keys": ["code"],
            "compare_fields": [
                {"dataset_field": "value", "asset_field": "value", "tolerance_minor": 10},
                {"dataset_field": "currency", "asset_field": "currency", "tolerance_minor": 0}
            ]
        }]));
        let mut assets = BTreeMap::new();
        assets.insert(
            "baseline".to_owned(),
            rows(json!([
                {"code": "A", "value": "90", "currency": "LYD"},
                {"code": "B", "value": "90", "currency": "EUR"}
            ])),
        );
        let result = execute_transform_pipeline(&datasets, &steps, &assets).expect("pipeline");
        assert_eq!(
            cell(&result, "comparison", 0, "_has_discrepancy"),
            &json!(false)
        );
        assert_eq!(
            cell(&result, "comparison", 0, "value_variance"),
            &json!("10")
        );
        assert_eq!(
            cell(&result, "comparison", 1, "_has_discrepancy"),
            &json!(true)
        );
        assert_eq!(
            cell(&result, "comparison", 1, "currency_expected"),
            &json!("EUR")
        );
        assert_eq!(
            cell(&result, "comparison", 1, "currency_variance"),
            &Value::Null
        );
    }

    #[test]
    fn chained_transforms_share_the_working_map() {
        let datasets = dataset_map(json!({"base": [{"k": "1", "v": "10"}]}));
        let steps = transforms(json!([
            {"operation": "COMPUTE_COLUMN", "target_dataset_id": "base", "output_column": "double",
             "formula": "MULTIPLY", "left_operand": "v", "right_operand": 2},
            {"operation": "PIVOT_DATASET", "source_dataset_id": "base", "output_dataset_id": "pivot",
             "row_key": "k", "column_key": "k", "value_key": "double", "aggregation": "SUM"}
        ]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        assert_eq!(cell(&result, "base", 0, "double"), &json!("20"));
        assert_eq!(cell(&result, "pivot", 0, "1"), &json!("20"));
    }

    #[test]
    fn missing_datasets_are_empty_not_errors() {
        let datasets = dataset_map(json!({}));
        let steps = transforms(json!([{
            "operation": "COMPUTE_COLUMN", "target_dataset_id": "absent", "output_column": "x",
            "formula": "ADD", "left_operand": "a", "right_operand": "b"
        }]));
        let result =
            execute_transform_pipeline(&datasets, &steps, &BTreeMap::new()).expect("pipeline");
        assert!(result.rows("absent").is_empty());
        assert_eq!(total_rows(&result), 0);
    }

    #[test]
    fn match_keys_use_js_string_coercion_and_null_never_matches() {
        let row: Row = rows(json!([{"id": 1}]))[0].clone();
        let string_row: Row = rows(json!([{"id": "1"}]))[0].clone();
        assert_eq!(
            match_key_of(&row, &["id".to_owned()]),
            match_key_of(&string_row, &["id".to_owned()])
        );
        let null_row: Row = rows(json!([{"id": null}]))[0].clone();
        assert_eq!(match_key_of(&null_row, &["id".to_owned()]), None);
        let missing_row: Row = rows(json!([{"other": 1}]))[0].clone();
        assert_eq!(match_key_of(&missing_row, &["id".to_owned()]), None);
        let quoted: Row = rows(json!([{"id": "a\"b"}])).remove(0);
        assert_eq!(
            match_key_of(&quoted, &["id".to_owned()]),
            Some("\"a\\\"b\"".to_owned())
        );
    }

    #[test]
    fn ordered_map_replaces_in_place_and_serialises_in_order() {
        let mut map: OrderedMap<i64> = OrderedMap::new();
        map.insert("b", 1);
        map.insert("a", 2);
        map.insert("b", 3);
        assert_eq!(
            map.keys().collect::<Vec<_>>(),
            vec!["b", "a"],
            "JS assignment keeps the original position"
        );
        assert_eq!(
            serde_json::to_value(&map).expect("serialises"),
            json!({"b": 3, "a": 2})
        );
        assert_eq!(map.get("b"), Some(&3));
        assert_eq!(map.remove("b"), Some(3));
        assert_eq!(map.keys().collect::<Vec<_>>(), vec!["a"]);
    }

    #[test]
    fn dataset_map_json_is_insertion_ordered() {
        let map = dataset_map(json!({"zeta": [], "alpha": []}));
        assert_eq!(map.keys().collect::<Vec<_>>(), vec!["zeta", "alpha"]);
        assert_eq!(map.to_json(), json!({"zeta": [], "alpha": []}));
    }
}
