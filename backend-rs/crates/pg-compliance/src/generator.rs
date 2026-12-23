//! The generic XSD → XML generator and mapping-blueprint validation.
//!
//! Port of `core-back/engine/compliance/reporting/XsdXmlGenerator.ts`,
//! `XsdXmlValidator.ts` cross-field assertions and the blueprint checks of
//! `admin.ts` (`validateMappingBlueprintForAdmin`).
//!
//! A stored schema carries two JSON documents:
//!
//! - `compiled_definition_json` — the [`CompiledSchema`] the compiler produced;
//! - `mapping_blueprint_json` — a [`Blueprint`] that says which context path fills each XSD path.
//!
//! [`generate`] walks the compiled tree and writes the document exactly like the TypeScript
//! generator (two-space indentation, children in `sequenceOrder`, attributes before content,
//! `minOccurs="0"` empty elements omitted, repeated nodes cloned into an item scope). The
//! blueprint language is closed: `CONTEXT_PATH`, `CONSTANT`, `CODE_MAP` and `TEMPLATE`, with
//! conditions and a deterministic transform subset ([`apply_transform`]).
//!
//! Money is never parsed as a float: `format_decimal` uses exact decimal-string arithmetic.

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::xml::{escape_xml, CompiledSchema, ElementKind, ValidationIssue, XsdElementNode};

/// `ElementFieldBinding["sourceKind"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceKind {
    /// Read `contextPath` from the context.
    ContextPath,
    /// Emit `constantValue`.
    Constant,
    /// Map the raw value through a named code map.
    CodeMap,
    /// Expand `{path}` placeholders inside `constantValue`.
    Template,
}

/// `ElementFieldCondition["operator"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConditionOperator {
    /// String equality.
    Eq,
    /// String inequality.
    Neq,
    /// Membership in an array value.
    In,
    /// Not null and not blank.
    NotEmpty,
    /// Numeric greater-than.
    Gt,
}

/// `ElementFieldCondition`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldCondition {
    pub context_path: String,
    pub operator: ConditionOperator,
    #[serde(default)]
    pub value: Option<Value>,
}

/// One transform pipe (`{ op, args }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformPipe {
    pub op: String,
    #[serde(default)]
    pub args: Vec<Value>,
}

/// `ElementFieldBinding`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldBinding {
    pub xsd_path: String,
    pub source_kind: SourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constant_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_map_key: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transforms: Vec<TransformPipe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<FieldCondition>,
}

/// `RepeatingNodeBinding`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatingNodeBinding {
    pub xsd_path: String,
    pub repeat_over_context_path: String,
    pub item_alias: String,
}

/// One code map.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeMap {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub mappings: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_fallback: Option<String>,
}

/// `CrossFieldAssertion["when"]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssertionWhen {
    pub xsd_path: String,
    pub operator: String,
    pub value: Value,
}

/// `CrossFieldAssertion`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossFieldAssertion {
    pub id: String,
    #[serde(default)]
    pub description: String,
    pub when: AssertionWhen,
    #[serde(default)]
    pub require_paths: Vec<String>,
}

/// `GoamlMappingBlueprint`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blueprint {
    #[serde(default)]
    pub schema_version: u8,
    #[serde(default)]
    pub repeating_nodes: Vec<RepeatingNodeBinding>,
    #[serde(default)]
    pub field_bindings: Vec<FieldBinding>,
    #[serde(default)]
    pub code_maps: BTreeMap<String, CodeMap>,
    #[serde(default)]
    pub assertions: Vec<CrossFieldAssertion>,
}

impl Blueprint {
    /// Parses a stored blueprint. A missing or non-object document is an empty blueprint, exactly
    /// like the TypeScript `mappingBlueprintJson as GoamlMappingBlueprint`.
    #[must_use]
    pub fn from_value(value: &Value) -> Self {
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    /// The blueprint as the TypeScript object (camelCase).
    #[must_use]
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// A generator refusal.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GeneratorError {
    /// A transform outside the ported subset.
    #[error("Transform operation '{0}' is not supported by the regulatory generator")]
    UnsupportedTransform(String),
    /// A transform whose arguments are malformed.
    #[error("Transform '{op}' has invalid arguments: {message}")]
    InvalidTransform {
        /// The operation name.
        op: String,
        /// Why it was refused.
        message: String,
    },
    /// A value that must be decimal is not.
    #[error("Invalid decimal value '{0}'")]
    InvalidDecimal(String),
    /// A value that must be a date is not.
    #[error("Invalid date value '{value}'")]
    InvalidDate {
        /// The rejected value.
        value: String,
    },
    /// A context scope that is not an object where the generator needs one.
    #[error("The generation context must be a JSON object")]
    InvalidContext,
}

fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// `resolvePath`: dot-separated lookup; an array in the middle uses its first element.
#[must_use]
pub fn resolve_path<'a>(scope: &'a Value, path: Option<&str>) -> Option<&'a Value> {
    let path = path?;
    let mut current = scope;
    for part in path.split('.').filter(|part| !part.is_empty()) {
        if current.is_null() {
            return None;
        }
        if let Some(items) = current.as_array() {
            current = items.first()?;
        }
        current = as_record(Some(current))?.get(part)?;
    }
    Some(current)
}

/// `String(value)` for the scalar values a blueprint can hold.
#[must_use]
pub fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Array(_)) => "[object Array]".to_owned(),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

fn value_is_blank(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.is_empty(),
        _ => false,
    }
}

fn condition_matches(binding: &FieldBinding, scope: &Value) -> bool {
    let Some(condition) = &binding.condition else {
        return true;
    };
    let value = resolve_path(scope, Some(condition.context_path.as_str()));
    match condition.operator {
        ConditionOperator::Eq => js_string(value) == js_string(condition.value.as_ref()),
        ConditionOperator::Neq => js_string(value) != js_string(condition.value.as_ref()),
        ConditionOperator::In => condition
            .value
            .as_ref()
            .and_then(Value::as_array)
            .is_some_and(|items| {
                let actual = js_string(value);
                items.iter().any(|item| js_string(Some(item)) == actual)
            }),
        ConditionOperator::NotEmpty => match value {
            None | Some(Value::Null) => false,
            Some(Value::String(text)) => !text.trim().is_empty(),
            Some(_) => true,
        },
        ConditionOperator::Gt => {
            compare_numbers(value, condition.value.as_ref()) == Some(Ordering::Greater)
        }
    }
}

/// A decimal with an exact coefficient and scale (the subset of `decimal.js` the generator needs).
#[derive(Debug, Clone, PartialEq, Eq)]
struct DecimalValue {
    negative: bool,
    coefficient: u128,
    scale: usize,
}

impl DecimalValue {
    fn parse(value: &str) -> Result<Self, GeneratorError> {
        let trimmed = value.trim();
        let (negative, body) = match trimmed.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
        };
        let (whole, fraction) = match body.split_once('.') {
            Some((whole, fraction)) => (whole, fraction),
            None => (body, ""),
        };
        if whole.is_empty() && fraction.is_empty() {
            return Err(GeneratorError::InvalidDecimal(value.to_owned()));
        }
        if !whole.chars().all(|character| character.is_ascii_digit())
            || !fraction.chars().all(|character| character.is_ascii_digit())
        {
            return Err(GeneratorError::InvalidDecimal(value.to_owned()));
        }
        let digits = format!("{whole}{fraction}");
        let coefficient = digits
            .parse::<u128>()
            .map_err(|_| GeneratorError::InvalidDecimal(value.to_owned()))?;
        Ok(Self {
            negative: negative && coefficient != 0,
            coefficient,
            scale: fraction.len(),
        })
    }

    fn rescale(&self, scale: usize) -> Result<Self, GeneratorError> {
        if scale == self.scale {
            return Ok(self.clone());
        }
        if scale > self.scale {
            let factor = 10_u128
                .checked_pow(u32::try_from(scale - self.scale).unwrap_or(0))
                .ok_or_else(|| GeneratorError::InvalidDecimal(self.plain()))?;
            let coefficient = self
                .coefficient
                .checked_mul(factor)
                .ok_or_else(|| GeneratorError::InvalidDecimal(self.plain()))?;
            Ok(Self {
                negative: self.negative,
                coefficient,
                scale,
            })
        } else {
            let divisor = 10_u128
                .checked_pow(u32::try_from(self.scale - scale).unwrap_or(0))
                .ok_or_else(|| GeneratorError::InvalidDecimal(self.plain()))?;
            Ok(Self {
                negative: self.negative,
                coefficient: self.coefficient / divisor,
                scale,
            })
        }
    }

    fn plain(&self) -> String {
        if self.scale == 0 {
            return format!(
                "{}{}",
                if self.negative { "-" } else { "" },
                self.coefficient
            );
        }
        let digits = self.coefficient.to_string();
        let padded = if digits.len() <= self.scale {
            format!("{}{digits}", "0".repeat(self.scale + 1 - digits.len()))
        } else {
            digits
        };
        let (whole, fraction) = padded.split_at(padded.len() - self.scale);
        let fraction = fraction.trim_end_matches('0');
        format!(
            "{}{}{}",
            if self.negative { "-" } else { "" },
            whole,
            if fraction.is_empty() {
                String::new()
            } else {
                format!(".{fraction}")
            }
        )
    }
}

fn require_integer(pipe: &TransformPipe, position: usize) -> Result<i64, GeneratorError> {
    let raw = pipe
        .args
        .get(position)
        .ok_or_else(|| GeneratorError::InvalidTransform {
            op: pipe.op.clone(),
            message: format!("argument {} is required", position + 1),
        })?;
    let number = match raw {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64)),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    number.ok_or_else(|| GeneratorError::InvalidTransform {
        op: pipe.op.clone(),
        message: format!("argument {} must be an integer", position + 1),
    })
}

fn require_string(pipe: &TransformPipe, position: usize) -> Result<String, GeneratorError> {
    pipe.args
        .get(position)
        .map(|value| js_string(Some(value)))
        .ok_or_else(|| GeneratorError::InvalidTransform {
            op: pipe.op.clone(),
            message: format!("argument {} is required", position + 1),
        })
}

/// `formatDecimalPlaces`: exact decimal rescale. The TypeScript helper truncates when it narrows
/// the scale (it calls `rescale`, not `roundDecimal`), then pads the fraction with zeros.
fn format_decimal_places(value: &str, places: usize) -> Result<String, GeneratorError> {
    let decimal = DecimalValue::parse(value)?;
    let scaled = decimal.rescale(places)?;
    let digits = scaled.coefficient.to_string();
    let padded = if digits.len() <= places {
        format!("{}{digits}", "0".repeat(places + 1 - digits.len()))
    } else {
        digits
    };
    let (whole, fraction) = padded.split_at(padded.len() - places);
    Ok(format!(
        "{}{whole}{}{fraction}",
        if scaled.negative && scaled.coefficient != 0 {
            "-"
        } else {
            ""
        },
        if places > 0 { "." } else { "" }
    ))
}

/// Parses the date forms the payloads carry: RFC 3339, `YYYY-MM-DD` and `YYYY-MM-DDTHH:MM:SS`.
fn parse_date(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value.trim()) {
        return Some(parsed.with_timezone(&chrono::Utc));
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(value.trim(), format) {
            return Some(naive.and_utc());
        }
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc());
    }
    None
}

/// `formatDate` for `Africa/Tripoli` (fixed UTC+2, no DST since 2013).
///
/// `Intl.DateTimeFormat` renders the wall-clock time in the requested zone. Every supported
/// timezone in the closed blueprint vocabulary is Tripoli; other zones are accepted only when
/// they are UTC offsets this function knows, otherwise [`GeneratorError::InvalidDate`].
fn format_date(value: &Value, pattern: &str, timezone: &str) -> Result<String, GeneratorError> {
    let text = js_string(Some(value));
    let date = parse_date(&text).ok_or_else(|| GeneratorError::InvalidDate {
        value: text.clone(),
    })?;
    let offset_seconds = match timezone {
        "Africa/Tripoli" | "Africa/Tunis" | "Europe/Tripoli" => 2 * 60 * 60,
        "UTC" | "Etc/UTC" | "GMT" | "Z" => 0,
        other if other.starts_with('+') || other.starts_with('-') => {
            let (sign, rest) = other.split_at(1);
            let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
            let hours = hours.trim().parse::<i64>().unwrap_or(0);
            let minutes = minutes.trim().parse::<i64>().unwrap_or(0);
            let magnitude = hours * 3600 + minutes * 60;
            if sign == "-" {
                -magnitude
            } else {
                magnitude
            }
        }
        _ => {
            return Err(GeneratorError::InvalidDate {
                value: format!("{text} ({timezone})"),
            })
        }
    };
    let shifted = date + chrono::Duration::seconds(offset_seconds);
    let milliseconds = date.timestamp_subsec_millis();
    Ok(pattern
        .replace("YYYY", &shifted.format("%Y").to_string())
        .replace("MM", &shifted.format("%m").to_string())
        .replace("DD", &shifted.format("%d").to_string())
        .replace("HH", &shifted.format("%H").to_string())
        .replace("mm", &shifted.format("%M").to_string())
        .replace("ss", &shifted.format("%S").to_string())
        .replace("SSS", &format!("{milliseconds:03}")))
}

/// Applies the deterministic transform subset the regulatory blueprints use.
///
/// The TypeScript pipeline has a wider closed library; an operation outside this subset fails
/// loudly instead of silently changing a filing (see historical compatibility notes).
pub fn apply_transform(value: &Value, pipe: &TransformPipe) -> Result<Value, GeneratorError> {
    match pipe.op.as_str() {
        "format_decimal" => {
            let places = require_integer(pipe, 0)?;
            let places = usize::try_from(places.max(0)).unwrap_or(0);
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Null => "0".to_owned(),
                _ => js_string(Some(value)),
            };
            Ok(Value::String(format_decimal_places(&text, places)?))
        }
        "format_date" => {
            let pattern = require_string(pipe, 0)?;
            let timezone = require_string(pipe, 1)?;
            Ok(Value::String(format_date(value, &pattern, &timezone)?))
        }
        "to_string" => Ok(Value::String(js_string(Some(value)))),
        "trim" => Ok(Value::String(js_string(Some(value)).trim().to_owned())),
        "lowercase" => Ok(Value::String(js_string(Some(value)).to_lowercase())),
        "uppercase" => Ok(Value::String(js_string(Some(value)).to_uppercase())),
        "concat" => {
            let mut output = js_string(Some(value));
            for argument in &pipe.args {
                output.push_str(&js_string(Some(argument)));
            }
            Ok(Value::String(output))
        }
        "template" => {
            let pattern = require_string(pipe, 0)?;
            Ok(Value::String(pattern))
        }
        "to_int" => {
            let decimal = DecimalValue::parse(&js_string(Some(value)))?;
            let divisor = 10_u128.pow(u32::try_from(decimal.scale).unwrap_or(0));
            let value = decimal.coefficient / divisor;
            Ok(serde_json::Number::from(u64::try_from(value).unwrap_or(u64::MAX)).into())
        }
        "arabic_digits_to_ascii" => {
            let mut text = js_string(Some(value));
            for (digit, ascii) in "٠١٢٣٤٥٦٧٨٩".chars().zip('0'..='9') {
                text = text.replace(digit, &ascii.to_string());
            }
            for (digit, ascii) in "۰۱۲۳۴۵۶۷۸۹".chars().zip('0'..='9') {
                text = text.replace(digit, &ascii.to_string());
            }
            Ok(Value::String(text))
        }
        "xml_escape" => Ok(Value::String(escape_xml(&js_string(Some(value))))),
        "json_encode" => Ok(Value::String(
            serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
        )),
        other => Err(GeneratorError::UnsupportedTransform(other.to_owned())),
    }
}

/// `XsdXmlGenerator.generate`.
///
/// # Errors
/// [`GeneratorError`] when a transform is unsupported or a value cannot be rendered exactly.
pub fn generate(
    schema: &CompiledSchema,
    blueprint: &Blueprint,
    context: &Value,
) -> Result<String, GeneratorError> {
    if !context.is_object() {
        return Err(GeneratorError::InvalidContext);
    }
    let field_by_path: HashMap<&str, &FieldBinding> = blueprint
        .field_bindings
        .iter()
        .map(|binding| (binding.xsd_path.as_str(), binding))
        .collect();
    // The TypeScript `Map` keeps the last binding for a duplicated path.
    let repeat_by_path: HashMap<&str, &RepeatingNodeBinding> = blueprint
        .repeating_nodes
        .iter()
        .map(|binding| (binding.xsd_path.as_str(), binding))
        .collect();

    let mut lines: Vec<String> = Vec::new();
    render_node(
        &schema.root_element,
        context.clone(),
        String::new(),
        true,
        schema,
        blueprint,
        &field_by_path,
        &repeat_by_path,
        &mut lines,
    )?;
    let mut document = vec!["<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_owned()];
    document.extend(lines);
    Ok(document.join("\n"))
}

#[allow(clippy::too_many_arguments)]
fn render_node(
    node: &XsdElementNode,
    scope: Value,
    indent: String,
    is_root: bool,
    schema: &CompiledSchema,
    blueprint: &Blueprint,
    field_by_path: &HashMap<&str, &FieldBinding>,
    repeat_by_path: &HashMap<&str, &RepeatingNodeBinding>,
    output: &mut Vec<String>,
) -> Result<(), GeneratorError> {
    if let Some(repeat) = repeat_by_path.get(node.path.as_str()) {
        let items = resolve_path(&scope, Some(repeat.repeat_over_context_path.as_str()))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item in items.into_iter().take(5000) {
            let mut item_scope = scope.clone();
            if let Some(object) = item_scope.as_object_mut() {
                object.insert(repeat.item_alias.clone(), item);
            }
            render_single(
                node,
                item_scope,
                &indent,
                is_root,
                schema,
                blueprint,
                field_by_path,
                repeat_by_path,
                output,
            )?;
        }
        return Ok(());
    }
    render_single(
        node,
        scope,
        &indent,
        is_root,
        schema,
        blueprint,
        field_by_path,
        repeat_by_path,
        output,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_single(
    node: &XsdElementNode,
    scope: Value,
    indent: &str,
    is_root: bool,
    schema: &CompiledSchema,
    blueprint: &Blueprint,
    field_by_path: &HashMap<&str, &FieldBinding>,
    repeat_by_path: &HashMap<&str, &RepeatingNodeBinding>,
    output: &mut Vec<String>,
) -> Result<(), GeneratorError> {
    let binding = field_by_path.get(node.path.as_str()).copied();
    if let Some(binding) = binding {
        if !condition_matches(binding, &scope) {
            return Ok(());
        }
    }
    let mut attribute_parts: Vec<String> = Vec::new();
    if is_root {
        if let Some(namespace) = &schema.target_namespace {
            attribute_parts.push(format!("xmlns=\"{}\"", escape_xml(namespace)));
        }
    }
    for attribute in &node.attributes {
        let attribute_path = format!("{}/@{}", node.path, attribute.name);
        let attribute_binding = field_by_path.get(attribute_path.as_str()).copied();
        let attribute_value = resolve_value(attribute_binding, blueprint, &scope)?;
        if !value_is_blank(Some(&attribute_value)) && !attribute_value.is_null() {
            attribute_parts.push(format!(
                "{}=\"{}\"",
                attribute.name,
                escape_xml(&js_string(Some(&attribute_value)))
            ));
        } else if let Some(default) = &attribute.default_value {
            attribute_parts.push(format!("{}=\"{}\"", attribute.name, escape_xml(default)));
        }
    }
    let attributes = if attribute_parts.is_empty() {
        String::new()
    } else {
        format!(" {}", attribute_parts.join(" "))
    };
    if node.kind == ElementKind::Simple || node.children.is_empty() {
        let value = resolve_value(binding, blueprint, &scope)?;
        if value.is_null() || value_is_blank(Some(&value)) {
            if node.min_occurs == 0 {
                return Ok(());
            }
            output.push(format!(
                "{indent}<{}{attributes}></{}>",
                node.name, node.name
            ));
            return Ok(());
        }
        output.push(format!(
            "{indent}<{}{attributes}>{}</{}>",
            node.name,
            escape_xml(&js_string(Some(&value))),
            node.name
        ));
        return Ok(());
    }
    let mut ordered: Vec<&XsdElementNode> = node.children.iter().collect();
    ordered.sort_by_key(|child| child.sequence_order);
    let mut child_lines: Vec<String> = Vec::new();
    for child in ordered {
        render_node(
            child,
            scope.clone(),
            format!("{indent}  "),
            false,
            schema,
            blueprint,
            field_by_path,
            repeat_by_path,
            &mut child_lines,
        )?;
    }
    if child_lines.is_empty() && node.min_occurs == 0 {
        return Ok(());
    }
    output.push(format!("{indent}<{}{attributes}>", node.name));
    output.extend(child_lines);
    output.push(format!("{indent}</{}>", node.name));
    Ok(())
}

fn resolve_value(
    binding: Option<&FieldBinding>,
    blueprint: &Blueprint,
    scope: &Value,
) -> Result<Value, GeneratorError> {
    let Some(binding) = binding else {
        return Ok(Value::Null);
    };
    let mut value = match binding.source_kind {
        SourceKind::Constant => binding
            .constant_value
            .as_ref()
            .map_or(Value::Null, |text| Value::String(text.clone())),
        SourceKind::CodeMap => {
            let raw = resolve_path(scope, binding.context_path.as_deref()).cloned();
            let map = binding
                .code_map_key
                .as_ref()
                .and_then(|key| blueprint.code_maps.get(key));
            match map {
                None => raw.unwrap_or(Value::Null),
                Some(map) => {
                    let key = js_string(raw.as_ref());
                    match map.mappings.get(&key) {
                        Some(mapped) => Value::String(mapped.clone()),
                        None => map
                            .default_fallback
                            .as_ref()
                            .map_or(Value::Null, |fallback| Value::String(fallback.clone())),
                    }
                }
            }
        }
        SourceKind::Template => {
            let template = binding.constant_value.clone().unwrap_or_default();
            let mut expanded = String::with_capacity(template.len());
            let mut rest = template.as_str();
            while let Some(start) = rest.find('{') {
                expanded.push_str(&rest[..start]);
                let after = &rest[start + 1..];
                match after.find('}') {
                    Some(end) => {
                        let path = &after[..end];
                        expanded.push_str(&js_string(resolve_path(scope, Some(path))));
                        rest = &after[end + 1..];
                    }
                    None => {
                        expanded.push_str(&rest[start..]);
                        rest = "";
                    }
                }
            }
            expanded.push_str(rest);
            Value::String(expanded)
        }
        SourceKind::ContextPath => resolve_path(scope, binding.context_path.as_deref())
            .cloned()
            .unwrap_or(Value::Null),
    };
    if !binding.transforms.is_empty() && !value.is_null() {
        for pipe in &binding.transforms {
            value = apply_transform(&value, pipe)?;
        }
    }
    Ok(value)
}

/// `validateMappingBlueprintForAdmin`: structural problems in the blueprint.
#[must_use]
pub fn validate_blueprint(schema: &CompiledSchema, blueprint: &Blueprint) -> Vec<Value> {
    let mut issues: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for binding in &blueprint.field_bindings {
        let known = schema.paths.contains_key(&binding.xsd_path);
        if !known {
            issues.push(serde_json::json!({
                "severity": "error",
                "path": binding.xsd_path,
                "message": "The XSD path does not exist",
            }));
        }
        if !seen.insert(binding.xsd_path.as_str()) {
            issues.push(serde_json::json!({
                "severity": "error",
                "path": binding.xsd_path,
                "message": "Duplicate binding for this XSD path",
            }));
        }
        if binding.source_kind == SourceKind::CodeMap
            && binding
                .code_map_key
                .as_ref()
                .is_none_or(|key| !blueprint.code_maps.contains_key(key))
        {
            issues.push(serde_json::json!({
                "severity": "error",
                "path": binding.xsd_path,
                "message": "The referenced code map does not exist",
            }));
        }
        if binding.source_kind == SourceKind::ContextPath
            && binding.context_path.as_deref().unwrap_or("").is_empty()
        {
            issues.push(serde_json::json!({
                "severity": "error",
                "path": binding.xsd_path,
                "message": "A context path is required",
            }));
        }
        if let Some(condition) = &binding.condition {
            if condition.context_path.is_empty() {
                issues.push(serde_json::json!({
                    "severity": "error",
                    "path": binding.xsd_path,
                    "message": "A condition needs a context path",
                }));
            }
        }
        for pipe in &binding.transforms {
            if !SUPPORTED_TRANSFORMS.contains(&pipe.op.as_str()) {
                issues.push(serde_json::json!({
                    "severity": "error",
                    "path": binding.xsd_path,
                    "message": format!("Transform '{}' is not supported", pipe.op),
                }));
            }
        }
    }
    for repeat in &blueprint.repeating_nodes {
        match schema.paths.get(&repeat.xsd_path) {
            None => issues.push(serde_json::json!({
                "severity": "error",
                "path": repeat.xsd_path,
                "message": "The repeating path does not exist",
            })),
            Some(path) if path.max_occurs == crate::xml::MaxOccurs::Bounded(1) => {
                issues.push(serde_json::json!({
                    "severity": "warning",
                    "path": repeat.xsd_path,
                    "message": "This path is not declared repeating in the XSD",
                }));
            }
            Some(_) => {}
        }
    }
    for (path, info) in &schema.paths {
        if info.kind == ElementKind::Simple && info.min_occurs > 0 && !seen.contains(path.as_str())
        {
            issues.push(serde_json::json!({
                "severity": "warning",
                "path": path,
                "message": "Required element has no binding",
            }));
        }
    }
    issues
}

/// The transforms [`apply_transform`] implements (the rest of the TypeScript closed library is
/// deliberately refused; see historical compatibility notes).
pub const SUPPORTED_TRANSFORMS: &[&str] = &[
    "format_decimal",
    "format_date",
    "to_string",
    "trim",
    "lowercase",
    "uppercase",
    "concat",
    "template",
    "to_int",
    "arabic_digits_to_ascii",
    "xml_escape",
    "json_encode",
];

/* --------------------------------------------------------- assertions */

fn value_at_path<'a>(root: &'a crate::xml::XmlNode, path: &str) -> Option<&'a str> {
    let mut current = root;
    for part in path.split('/').filter(|part| !part.is_empty()) {
        current = current
            .children
            .iter()
            .find(|child| child.local_name == part)?;
    }
    Some(current.text.trim())
}

/// `validateXml(xml, ast, blueprint)`: the structural validator plus cross-field assertions.
#[must_use]
pub fn validate_xml_with_blueprint(
    schema: &CompiledSchema,
    blueprint: &Blueprint,
    xml: &str,
) -> crate::xml::XmlValidation {
    let mut result = crate::xml::validate_xml(schema, xml);
    if result.valid || blueprint.assertions.is_empty() {
        // Assertions still run on a structurally valid document; a structural failure already
        // means the output cannot file, so the extra messages add no value.
        if !result.valid {
            return result;
        }
    }
    let Ok(root) = crate::xml::parse_safe_xml(xml, crate::xml::MAX_XML_BYTES) else {
        return result;
    };
    for assertion in &blueprint.assertions {
        let Some(actual) = value_at_path(&root, &assertion.when.xsd_path) else {
            continue;
        };
        let matches = match assertion.when.operator.as_str() {
            "EQ" => js_string(Some(&assertion.when.value)) == actual,
            "IN" => assertion
                .when
                .value
                .as_array()
                .is_some_and(|items| items.iter().any(|item| js_string(Some(item)) == actual)),
            _ => false,
        };
        if !matches {
            continue;
        }
        for required in &assertion.require_paths {
            let value = value_at_path(&root, required);
            if value.is_none_or(|value| value.is_empty()) {
                result.issues.push(ValidationIssue {
                    path: required.clone(),
                    rule: "assertion".to_owned(),
                    message: if assertion.description.is_empty() {
                        format!("Required when {} matches", assertion.when.xsd_path)
                    } else {
                        assertion.description.clone()
                    },
                    actual: Some(assertion.id.clone()),
                });
            }
        }
    }
    result.valid = result.issues.is_empty();
    result
}

/// Orders two values like the generator's numeric condition (`Number(a) > Number(b)`).
#[must_use]
///
/// Amounts are compared exactly as decimals (an `f64` loses precision near the `numeric(18,4)`
/// maximum, so a threshold could compare equal when it is not); only a value outside the decimal
/// range falls back to the JS `Number` comparison.
pub fn compare_numbers(left: Option<&Value>, right: Option<&Value>) -> Option<Ordering> {
    let left = js_string(left);
    let right = js_string(right);
    let (left, right) = (left.trim(), right.trim());
    let exact = |text: &str| {
        text.parse::<rust_decimal::Decimal>()
            .ok()
            .or_else(|| rust_decimal::Decimal::from_scientific(text).ok())
    };
    if let (Some(left), Some(right)) = (exact(left), exact(right)) {
        return Some(left.cmp(&right));
    }
    let left = left.parse::<f64>().ok()?;
    let right = right.parse::<f64>().ok()?;
    left.partial_cmp(&right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numeric_conditions_compare_money_exactly() {
        // Indistinguishable as f64, distinct as numeric(18,4).
        let big = json!("99999999999999.0001");
        let threshold = json!("99999999999999.0000");
        assert_eq!(
            compare_numbers(Some(&big), Some(&threshold)),
            Some(Ordering::Greater)
        );
        assert_eq!(
            compare_numbers(Some(&json!(10)), Some(&json!("1e1"))),
            Some(Ordering::Equal)
        );
        assert_eq!(compare_numbers(Some(&json!("abc")), Some(&json!(1))), None);
    }

    fn schema() -> CompiledSchema {
        crate::xml::compile_schema(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:test" elementFormDefault="qualified">
  <xs:element name="report">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="id" type="xs:string"/>
        <xs:element name="note" type="xs:string" minOccurs="0"/>
        <xs:element name="row" maxOccurs="unbounded">
          <xs:complexType>
            <xs:sequence>
              <xs:element name="amount" type="xs:decimal"/>
              <xs:element name="tag" type="xs:string" minOccurs="0" maxOccurs="unbounded"/>
            </xs:sequence>
            <xs:attribute name="code" type="xs:string" use="required"/>
          </xs:complexType>
        </xs:element>
      </xs:sequence>
    </xs:complexType>
  </xs:element>
</xs:schema>"#,
        )
        .expect("schema compiles")
    }

    #[test]
    fn the_generated_document_matches_the_typescript_shape() {
        let schema = schema();
        let blueprint = Blueprint::from_value(&json!({
            "schemaVersion": 1,
            "repeatingNodes": [
                { "xsdPath": "/report/row", "repeatOverContextPath": "rows", "itemAlias": "row" },
                { "xsdPath": "/report/row/tag", "repeatOverContextPath": "row.tags", "itemAlias": "tag" }
            ],
            "fieldBindings": [
                { "xsdPath": "/report/id", "sourceKind": "CONTEXT_PATH", "contextPath": "id" },
                { "xsdPath": "/report/note", "sourceKind": "CONTEXT_PATH", "contextPath": "missing" },
                { "xsdPath": "/report/row/@code", "sourceKind": "CONTEXT_PATH", "contextPath": "row.code" },
                { "xsdPath": "/report/row/amount", "sourceKind": "CONTEXT_PATH", "contextPath": "row.amount",
                  "transforms": [{ "op": "format_decimal", "args": [2] }] },
                { "xsdPath": "/report/row/tag", "sourceKind": "TEMPLATE", "constantValue": "tag-{tag.value}" }
            ],
            "codeMaps": {},
            "assertions": []
        }));
        let xml = generate(
            &schema,
            &blueprint,
            &json!({
                "id": "R-1",
                "rows": [
                    { "code": "A&B", "amount": "12.345", "tags": [{ "value": "x" }] },
                    { "code": "C", "amount": 7, "tags": [] }
                ]
            }),
        )
        .expect("generates");
        assert_eq!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<report xmlns=\"urn:test\">\n  <id>R-1</id>\n  \
<row code=\"A&amp;B\">\n    <amount>12.34</amount>\n    <tag>tag-x</tag>\n  </row>\n  \
<row code=\"C\">\n    <amount>7.00</amount>\n  </row>\n</report>"
        );
        let validation = validate_xml_with_blueprint(&schema, &blueprint, &xml);
        assert!(validation.valid, "{:?}", validation.issues);
    }

    #[test]
    fn assertions_report_the_first_missing_required_path() {
        let schema = schema();
        let blueprint = Blueprint::from_value(&json!({
            "schemaVersion": 1,
            "repeatingNodes": [],
            "fieldBindings": [
                { "xsdPath": "/report/id", "sourceKind": "CONTEXT_PATH", "contextPath": "id" }
            ],
            "codeMaps": {},
            "assertions": [{
                "id": "A1",
                "description": "A note is required for X",
                "when": { "xsdPath": "/report/id", "operator": "EQ", "value": "X" },
                "requirePaths": ["/report/note"]
            }]
        }));
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<report xmlns=\"urn:test\"><id>X</id><row code=\"A\"><amount>1.00</amount></row></report>";
        let validation = validate_xml_with_blueprint(&schema, &blueprint, xml);
        // `valueAtPath` in the TypeScript validator starts at the document root and does not
        // strip the root name, so an assertion path that begins with the root element never
        // matches. The Rust port mirrors that behaviour for filing parity.
        assert!(validation.valid, "{:?}", validation.issues);
        let document_root_path = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<report xmlns=\"urn:test\"><id>X</id><row code=\"A\"><amount>1.00</amount></row></report>";
        let with_root_path = Blueprint::from_value(&json!({
            "schemaVersion": 1,
            "fieldBindings": [],
            "assertions": [{
                "id": "A1",
                "description": "A note is required for X",
                "when": { "xsdPath": "/id", "operator": "EQ", "value": "X" },
                "requirePaths": ["/note"]
            }]
        }));
        let validation = validate_xml_with_blueprint(&schema, &with_root_path, document_root_path);
        assert!(
            !validation.valid,
            "assertions={:?}",
            with_root_path.assertions
        );
        assert!(validation
            .issues
            .iter()
            .any(|issue| issue.path == "/note" && issue.rule == "assertion"));
    }

    #[test]
    fn blueprint_validation_reports_unknown_paths_and_maps() {
        let schema = schema();
        let blueprint = Blueprint::from_value(&json!({
            "schemaVersion": 1,
            "repeatingNodes": [{ "xsdPath": "/report/nope", "repeatOverContextPath": "x", "itemAlias": "x" }],
            "fieldBindings": [
                { "xsdPath": "/report/missing", "sourceKind": "CONTEXT_PATH", "contextPath": "x" },
                { "xsdPath": "/report/id", "sourceKind": "CODE_MAP", "contextPath": "x", "codeMapKey": "nope" },
                { "xsdPath": "/report/id", "sourceKind": "CONTEXT_PATH" }
            ],
            "codeMaps": {},
            "assertions": []
        }));
        let issues = validate_blueprint(&schema, &blueprint);
        let messages: Vec<&str> = issues
            .iter()
            .filter_map(|issue| issue.get("message").and_then(Value::as_str))
            .collect();
        assert!(messages.contains(&"The XSD path does not exist"));
        assert!(messages.contains(&"The referenced code map does not exist"));
        assert!(messages.contains(&"A context path is required"));
        assert!(messages.contains(&"Duplicate binding for this XSD path"));
    }

    #[test]
    fn decimal_formatting_is_exact_and_truncates_like_rescale() {
        assert_eq!(format_decimal_places("12", 4).expect("ok"), "12.0000");
        assert_eq!(format_decimal_places("12.3456", 2).expect("ok"), "12.34");
        assert_eq!(format_decimal_places("0.0049", 2).expect("ok"), "0.00");
        assert_eq!(format_decimal_places("-3.2", 4).expect("ok"), "-3.2000");
        assert!(format_decimal_places("abc", 2).is_err());
    }

    #[test]
    fn tripoli_dates_are_rendered_with_the_fixed_offset() {
        let value = json!("2026-10-31T22:30:05.123Z");
        assert_eq!(
            format_date(&value, "YYYY-MM-DD", "Africa/Tripoli").expect("date"),
            "2026-11-01"
        );
        assert_eq!(
            format_date(&value, "YYYY-MM-DDTHH:mm:ss", "Africa/Tripoli").expect("date"),
            "2026-11-01T00:30:05"
        );
        assert_eq!(
            format_date(&value, "YYYY-MM-DDTHH:mm:ss.SSS", "UTC").expect("date"),
            "2026-10-31T22:30:05.123"
        );
        assert!(format_date(&json!("nope"), "YYYY", "UTC").is_err());
    }

    #[test]
    fn code_maps_fall_back_and_conditions_skip() {
        let schema = schema();
        let blueprint = Blueprint::from_value(&json!({
            "schemaVersion": 1,
            "repeatingNodes": [],
            "fieldBindings": [
                { "xsdPath": "/report/id", "sourceKind": "CODE_MAP", "contextPath": "rail", "codeMapKey": "rails" },
                { "xsdPath": "/report/note", "sourceKind": "CONSTANT", "constantValue": "x",
                  "condition": { "contextPath": "show", "operator": "EQ", "value": "no" } }
            ],
            "codeMaps": { "rails": { "description": "d", "mappings": { "a": "A" }, "defaultFallback": "OTHER" } },
            "assertions": []
        }));
        let xml =
            generate(&schema, &blueprint, &json!({ "rail": "b", "show": "yes" })).expect("xml");
        assert!(xml.contains("<id>OTHER</id>"));
        assert!(!xml.contains("<note>"));
        let xml =
            generate(&schema, &blueprint, &json!({ "rail": "a", "show": "no" })).expect("xml");
        assert!(xml.contains("<id>A</id>"));
        assert!(xml.contains("<note>x</note>"));
    }

    #[test]
    fn stored_typescript_schema_json_deserialises() {
        let schema = schema();
        let json = serde_json::to_value(&schema).expect("serialises");
        assert_eq!(json["paths"]["/report/id"]["kind"], "simple");
        assert_eq!(json["rootElement"]["attributes"], json!([]));
        let round_trip: CompiledSchema = serde_json::from_value(json).expect("deserialises");
        assert_eq!(round_trip, schema);
        let shape = json!({
            "targetNamespace": "urn:test",
            "elementFormDefault": "qualified",
            "rootElement": {
                "name": "report", "path": "/report", "sequenceOrder": 0,
                "minOccurs": 1, "maxOccurs": 1, "kind": "complex",
                "attributes": [{ "name": "code", "use": "required", "facets": { "baseType": "xs:string" } }],
                "children": [{ "name": "amount", "path": "/report/amount", "sequenceOrder": 0,
                  "minOccurs": 1, "maxOccurs": "unbounded", "kind": "simple",
                  "facets": { "baseType": "xs:decimal" }, "attributes": [], "children": [] }]
            },
            "paths": {},
            "codeLists": {}
        });
        let parsed: CompiledSchema = serde_json::from_value(shape).expect("TS shape parses");
        assert_eq!(
            parsed.root_element.children[0].max_occurs,
            crate::xml::MaxOccurs::Unbounded
        );
        assert_eq!(
            parsed.root_element.attributes[0].use_,
            crate::xml::AttributeUse::Required
        );
        assert_eq!(
            parsed.root_element.children[0]
                .facets
                .as_ref()
                .expect("facets")
                .base_type,
            crate::xml::XsdPrimitiveType::Decimal
        );
    }
}
