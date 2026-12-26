//! Generated and template-backed regulatory workbooks.
//!
//! Port of `core-back/lib/xlsx/regulatoryWorkbook.ts` (data binding, validation issues, template
//! anchors and cell writing) on top of `rust_xlsxwriter` for generated workbooks and a small
//! tag-level cell writer for uploaded templates (no `exceljs` in Rust).
//!
//! Cell semantics follow the TypeScript `writeCell`:
//! - an empty input writes no cell;
//! - `number` writes an Excel double (money is still exact in the encrypted payload);
//! - `date` writes the Excel serial number;
//! - `boolean` writes a boolean;
//! - every other value is text, prefixed with an apostrophe when it starts with `=`, `+`, `-` or
//!   `@` (the same formula-injection guard).
//!
//! The crate has no JSON dependency: the route resolves the stored context paths and passes a
//! [`WorkbookRenderContext`]. The template writer replaces/adds `<c>` elements in the worksheet
//! XML and rebuilds the zip, preserving every other part (styles, shared strings, drawings)
//! byte-for-byte.

#![forbid(unsafe_code)]

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::str::FromStr;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::OfficeError;
use crate::template::{column_letters, TemplateIssue, WorkbookTemplate};

/// One workbook column (`XlsxColumn`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookColumn {
    /// Row key.
    pub key: String,
    /// Header text.
    pub header: String,
    /// `string`, `number`, `date`, `boolean` or `list`.
    #[serde(rename = "type")]
    pub kind: String,
    /// A blank required cell is a validation issue.
    #[serde(default)]
    pub required: bool,
    /// Column width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    /// Number format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
    /// Allowed values for a `list` column.
    #[serde(default)]
    pub list: Vec<String>,
}

/// One total row entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbookTotal {
    /// Column key.
    pub column: String,
    /// `sum`.
    #[serde(default)]
    pub function: String,
}

/// `rows`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbookRows {
    /// Context path of the row list.
    #[serde(rename = "repeatOver")]
    pub repeat_over: String,
}

/// One sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookSheet {
    /// Sheet name.
    pub name: String,
    /// Render order.
    pub order: u32,
    /// Columns.
    #[serde(default)]
    pub columns: Vec<WorkbookColumn>,
    /// Row source.
    pub rows: WorkbookRows,
    /// Totals.
    #[serde(default)]
    pub totals: Vec<WorkbookTotal>,
}

/// One narrative section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookNarrativeSection {
    /// Context key.
    pub key: String,
    /// Display title.
    pub title: String,
    /// A blank value is a validation issue.
    #[serde(default)]
    pub required: bool,
    /// Maximum characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
}

/// One workbook validation rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookValidation {
    /// Rule id.
    pub id: String,
    /// `TOTAL_MATCH`, `ROW_COUNT` or `REQUIRED_SECTION`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Context path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
    /// Column key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// Expected value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<ValidationValue>,
}

/// The expected value of a workbook validation (the subset the rules compare).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ValidationValue {
    /// A number.
    Number(f64),
    /// A string.
    Text(String),
    /// A boolean.
    Boolean(bool),
}

impl ValidationValue {
    /// The numeric reading (`Number(1)` or `"1"`).
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            Self::Text(text) => text.trim().parse::<f64>().ok(),
            Self::Boolean(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        }
    }

    /// The text reading.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// `XlsxWorkbookSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookSchema {
    /// 1.
    #[serde(default)]
    pub schema_version: u8,
    /// `GENERATED` or `TEMPLATE`.
    #[serde(default)]
    pub mode: String,
    /// Sheets.
    #[serde(default)]
    pub sheets: Vec<WorkbookSheet>,
    /// Narrative sheet sections.
    #[serde(default)]
    pub narrative_sections: Vec<WorkbookNarrativeSection>,
    /// Validation rules.
    #[serde(default)]
    pub validations: Vec<WorkbookValidation>,
}

/// One resolved cell.
#[derive(Debug, Clone, PartialEq)]
pub enum CellInput {
    /// A string (the renderer applies `safeText`).
    Text(String),
    /// A number.
    Number(f64),
    /// A boolean.
    Boolean(bool),
}

/// The resolved workbook context the route builds from the canonical report context.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorkbookRenderContext {
    /// Row source (`repeatOver`) → rows (column key → cell).
    pub rows: BTreeMap<String, Vec<BTreeMap<String, CellInput>>>,
    /// Narrative section key → text.
    pub narrative: BTreeMap<String, String>,
    /// Validation id → resolved expected value (`TOTAL_MATCH`) or null check (`REQUIRED_SECTION`).
    pub validation_values: BTreeMap<String, f64>,
    /// Validation id → whether the required section/text is present.
    pub validation_present: BTreeMap<String, bool>,
}

/// `XlsxTemplateColumnBinding`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxTemplateColumnBinding {
    /// Column key in the workbook schema.
    pub key: String,
    /// Header when the schema has no column definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// Named range anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_range: Option<String>,
    /// Column letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// Value type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// `XlsxTemplateSheetBinding["totals"][n]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxTemplateTotalBinding {
    /// Column key.
    pub column: String,
    /// `sum`.
    #[serde(default)]
    pub function: String,
    /// Named range anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_range: Option<String>,
    /// Row anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
}

/// `XlsxTemplateSheetBinding`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxTemplateSheetBinding {
    /// Sheet name.
    pub name: String,
    /// Excel table name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_name: Option<String>,
    /// Named range anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_name: Option<String>,
    /// Header row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_row: Option<u32>,
    /// First data row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_start_row: Option<u32>,
    /// Prototype row (style source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prototype_row: Option<u32>,
    /// Column bindings.
    #[serde(default)]
    pub columns: Vec<XlsxTemplateColumnBinding>,
    /// Totals.
    #[serde(default)]
    pub totals: Vec<XlsxTemplateTotalBinding>,
}

/// `XlsxTemplateNarrativeBinding`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxTemplateNarrativeBinding {
    /// Narrative key.
    pub key: String,
    /// Named range anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_range: Option<String>,
    /// Cell anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
}

/// `XlsxTemplateBinding`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxTemplateBinding {
    /// `TEMPLATE`.
    #[serde(default)]
    pub mode: String,
    /// Sheet bindings.
    #[serde(default)]
    pub sheets: Vec<XlsxTemplateSheetBinding>,
    /// Narrative bindings.
    #[serde(default)]
    pub narrative: Vec<XlsxTemplateNarrativeBinding>,
    /// Named ranges.
    #[serde(default)]
    pub named_ranges: Vec<String>,
}

/// Zero-allocation formula-injection guard for text cells and headers.
///
/// Prefixes values starting with `=`, `+`, `-`, `@`, `\t`, or `\r`, as well as values whose
/// first non-whitespace character is one of `=`, `+`, `-`, or `@`, with `'`.
#[must_use]
pub fn safe_text_cow(value: &str) -> Cow<'_, str> {
    let starts_dangerous = value.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let trimmed_dangerous =
        !starts_dangerous && value.trim_start().starts_with(['=', '+', '-', '@']);
    if starts_dangerous || trimmed_dangerous {
        Cow::Owned(format!("'{value}"))
    } else {
        Cow::Borrowed(value)
    }
}

/// `safeText`: prefix a formula-looking string with an apostrophe.
#[must_use]
pub fn safe_text(value: &str) -> String {
    safe_text_cow(value).into_owned()
}

/// Excel serial number of an ISO date/time (`1899-12-30` epoch, no leap-year bug beyond Excel's).
#[must_use]
pub fn excel_serial(value: &str) -> Option<f64> {
    let text = value.trim();
    let (date, time) = match text.split_once(['T', ' ']) {
        Some((date, time)) => (date, Some(time.trim_end_matches('Z'))),
        None => (text, None),
    };
    let mut parts = date.split('-');
    let year = parts.next()?.parse::<i64>().ok()?;
    let month = parts.next()?.parse::<i64>().ok()?;
    let day = parts.next()?.parse::<i64>().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's civil-date algorithm: days since 1970-01-01.
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_adjusted = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_adjusted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days_since_epoch = era * 146_097 + day_of_era - 719_468;
    let seconds_of_day = match time {
        None => 0.0,
        Some(time) => {
            let mut fields = time.split(':');
            let hours = fields.next()?.parse::<f64>().ok()?;
            let minutes = fields.next().unwrap_or("0").parse::<f64>().ok()?;
            let seconds = fields.next().unwrap_or("0").parse::<f64>().ok()?;
            hours * 3600.0 + minutes * 60.0 + seconds
        }
    };
    // 1970-01-01 is serial 25569.
    Some(days_since_epoch as f64 + 25_569.0 + seconds_of_day / 86_400.0)
}

fn cell_for(column: &WorkbookColumn, value: Option<&CellInput>) -> Option<CellInput> {
    let value = value?;
    match (column.kind.as_str(), value) {
        ("number", CellInput::Number(number)) => Some(CellInput::Number(*number)),
        ("number", CellInput::Text(text)) => text.trim().parse::<f64>().ok().map(CellInput::Number),
        ("date", CellInput::Text(text)) => excel_serial(text).map(CellInput::Number),
        ("date", CellInput::Number(number)) => Some(CellInput::Number(*number)),
        ("boolean", CellInput::Boolean(flag)) => Some(CellInput::Boolean(*flag)),
        ("boolean", CellInput::Text(text)) => Some(CellInput::Boolean(
            !text.is_empty() && text != "false" && text != "0",
        )),
        ("boolean", CellInput::Number(number)) => Some(CellInput::Boolean(*number != 0.0)),
        (_, CellInput::Text(text)) => {
            if text.is_empty() {
                None
            } else {
                Some(CellInput::Text(safe_text(text)))
            }
        }
        (_, CellInput::Number(number)) => Some(CellInput::Number(*number)),
        (_, CellInput::Boolean(flag)) => Some(CellInput::Boolean(*flag)),
    }
}

fn write_cell(
    worksheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    column: u16,
    value: &CellInput,
) -> Result<(), OfficeError> {
    let result = match value {
        CellInput::Text(text) => worksheet.write_string(row, column, text.as_str()),
        CellInput::Number(number) => worksheet.write_number(row, column, *number),
        CellInput::Boolean(flag) => worksheet.write_boolean(row, column, *flag),
    };
    result.map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
    Ok(())
}

fn validate_sheet(
    sheet: &WorkbookSheet,
    rows: &[BTreeMap<String, CellInput>],
    issues: &mut Vec<TemplateIssue>,
) {
    for (index, row) in rows.iter().enumerate() {
        for column in &sheet.columns {
            let value = row.get(&column.key);
            let blank = value.is_none_or(|value| match value {
                CellInput::Text(text) => text.trim().is_empty(),
                _ => false,
            });
            if column.required && blank {
                issues.push(TemplateIssue {
                    path: format!("{}/{}/{}", sheet.name, index + 1, column.key),
                    rule: "required".to_owned(),
                    message: "Required value is missing".to_owned(),
                    actual: None,
                });
            }
            let Some(value) = value else {
                continue;
            };
            if column.kind == "number" {
                let numeric = match value {
                    CellInput::Number(_) => true,
                    CellInput::Text(text) => text.trim().parse::<f64>().is_ok(),
                    CellInput::Boolean(_) => false,
                };
                if !numeric {
                    issues.push(TemplateIssue {
                        path: format!("{}/{}/{}", sheet.name, index + 1, column.key),
                        rule: "type".to_owned(),
                        message: "Value must be numeric".to_owned(),
                        actual: Some(match value {
                            CellInput::Text(text) => text.clone(),
                            _ => String::new(),
                        }),
                    });
                }
            }
            if column.kind == "list" && !column.list.is_empty() {
                let actual = match value {
                    CellInput::Text(text) => text.clone(),
                    CellInput::Number(number) => number.to_string(),
                    CellInput::Boolean(flag) => flag.to_string(),
                };
                if !column.list.contains(&actual) {
                    issues.push(TemplateIssue {
                        path: format!("{}/{}/{}", sheet.name, index + 1, column.key),
                        rule: "list".to_owned(),
                        message: format!("Value must be one of: {}", column.list.join(", ")),
                        actual: Some(actual),
                    });
                }
            }
        }
    }
}

fn narrative_rows(
    schema: &WorkbookSchema,
    context: &WorkbookRenderContext,
    issues: &mut Vec<TemplateIssue>,
) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for section in &schema.narrative_sections {
        let text = safe_text(
            context
                .narrative
                .get(&section.key)
                .map_or("", String::as_str),
        );
        rows.push((section.title.clone(), text.clone()));
        if section.required && text.trim().is_empty() {
            issues.push(TemplateIssue {
                path: format!("/narrative/{}", section.key),
                rule: "required".to_owned(),
                message: format!("Narrative section '{}' is required", section.title),
                actual: None,
            });
        }
        if let Some(max) = section.max_length {
            if text.chars().count() > max {
                issues.push(TemplateIssue {
                    path: format!("/narrative/{}", section.key),
                    rule: "maxLength".to_owned(),
                    message: format!(
                        "Narrative section '{}' exceeds {max} characters",
                        section.title
                    ),
                    actual: None,
                });
            }
        }
    }
    rows
}

fn parse_decimal(raw: &str) -> Option<Decimal> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains(['e', 'E']) {
        Decimal::from_scientific(trimmed).ok()
    } else {
        Decimal::from_str(trimmed).ok()
    }
}

fn decimal_from_f64(number: f64) -> Option<Decimal> {
    if !number.is_finite() {
        return None;
    }
    parse_decimal(&number.to_string())
}

fn sum_column(rows: &[BTreeMap<String, CellInput>], column: &str) -> Decimal {
    rows.iter()
        .filter_map(|row| row.get(column))
        .filter_map(|value| match value {
            CellInput::Text(text) => parse_decimal(text),
            CellInput::Number(number) => decimal_from_f64(*number),
            CellInput::Boolean(_) => None,
        })
        .fold(Decimal::ZERO, Decimal::saturating_add)
}

fn run_validations(
    schema: &WorkbookSchema,
    context: &WorkbookRenderContext,
    issues: &mut Vec<TemplateIssue>,
) {
    let mut ordered: Vec<&WorkbookSheet> = schema.sheets.iter().collect();
    ordered.sort_by_key(|sheet| sheet.order);
    for validation in &schema.validations {
        match validation.kind.as_str() {
            "TOTAL_MATCH" => {
                let Some((expected, column)) = context
                    .validation_values
                    .get(&validation.id)
                    .zip(validation.column.as_deref())
                else {
                    continue;
                };
                let Some(sheet) = ordered
                    .iter()
                    .find(|sheet| sheet.columns.iter().any(|entry| entry.key == column))
                else {
                    continue;
                };
                let rows = context
                    .rows
                    .get(&sheet.rows.repeat_over)
                    .cloned()
                    .unwrap_or_default();
                let actual = sum_column(&rows, column);
                let Some(expected_decimal) = decimal_from_f64(*expected) else {
                    continue;
                };
                let tolerance = Decimal::new(1, 4);
                let exceeds = actual
                    .checked_sub(expected_decimal)
                    .is_none_or(|diff| diff.abs() > tolerance);
                if exceeds {
                    issues.push(TemplateIssue {
                        path: format!("/validations/{}", validation.id),
                        rule: "TOTAL_MATCH".to_owned(),
                        message: format!("Column total {actual} does not match {expected_decimal}"),
                        actual: None,
                    });
                }
            }
            "ROW_COUNT" => {
                let Some(expected) = validation.value.as_ref().and_then(ValidationValue::as_f64)
                else {
                    continue;
                };
                for sheet in &ordered {
                    let rows = context
                        .rows
                        .get(&sheet.rows.repeat_over)
                        .map_or(0, Vec::len);
                    if Some(rows as f64) != Some(expected) {
                        issues.push(TemplateIssue {
                            path: format!("/validations/{}", validation.id),
                            rule: "ROW_COUNT".to_owned(),
                            message: format!(
                                "Sheet {} has {} rows, expected {}",
                                sheet.name, rows, expected
                            ),
                            actual: None,
                        });
                    }
                }
            }
            "REQUIRED_SECTION"
                if context
                    .validation_present
                    .get(&validation.id)
                    .is_some_and(|present| !present) =>
            {
                let section_key = validation
                    .value
                    .as_ref()
                    .and_then(ValidationValue::as_str)
                    .map(str::to_owned)
                    .or_else(|| validation.context_path.clone());
                issues.push(TemplateIssue {
                    path: format!("/validations/{}", validation.id),
                    rule: "REQUIRED_SECTION".to_owned(),
                    message: format!(
                        "Required section '{}' is missing",
                        section_key.as_deref().unwrap_or("")
                    ),
                    actual: None,
                });
            }
            _ => {}
        }
    }
}

/// `renderRegulatoryWorkbook` for a generated (non-template) schema.
///
/// # Errors
/// [`OfficeError`] when the workbook cannot be written.
pub fn render_generated_workbook(
    schema: &WorkbookSchema,
    context: &WorkbookRenderContext,
) -> Result<(Vec<u8>, Vec<TemplateIssue>), OfficeError> {
    use rust_xlsxwriter::{Format, Workbook};

    let mut issues = Vec::new();
    let mut workbook = Workbook::new();
    let header = Format::new().set_bold();
    let mut ordered: Vec<&WorkbookSheet> = schema.sheets.iter().collect();
    ordered.sort_by_key(|sheet| sheet.order);
    for sheet in ordered {
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name(sheet.name.as_str())
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        for (index, column) in sheet.columns.iter().enumerate() {
            let column_index = u16::try_from(index)
                .map_err(|_| OfficeError::XlsxRender("too many columns".to_owned()))?;
            let header_text = safe_text_cow(column.header.as_str());
            worksheet
                .write_string_with_format(0, column_index, header_text.as_ref(), &header)
                .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
            worksheet
                .set_column_width(column_index, f64::from(column.width.unwrap_or(18)))
                .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        }
        worksheet
            .set_freeze_panes(1, 0)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        let rows = context
            .rows
            .get(&sheet.rows.repeat_over)
            .cloned()
            .unwrap_or_default();
        for (row_index, row) in rows.iter().enumerate() {
            let target_row = u32::try_from(row_index + 1)
                .map_err(|_| OfficeError::XlsxRender("too many rows".to_owned()))?;
            for (column_index, column) in sheet.columns.iter().enumerate() {
                let target_column = u16::try_from(column_index)
                    .map_err(|_| OfficeError::XlsxRender("too many columns".to_owned()))?;
                if let Some(cell) = cell_for(column, row.get(&column.key)) {
                    write_cell(worksheet, target_row, target_column, &cell)?;
                }
            }
        }
        if !sheet.totals.is_empty() {
            let total_row = u32::try_from(rows.len() + 1)
                .map_err(|_| OfficeError::XlsxRender("too many rows".to_owned()))?;
            worksheet
                .write_string_with_format(total_row, 0, "Total", &header)
                .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
            for total in &sheet.totals {
                let Some(index) = sheet
                    .columns
                    .iter()
                    .position(|column| column.key == total.column)
                else {
                    continue;
                };
                let sum = sum_column(&rows, &total.column).to_f64().unwrap_or(0.0);
                let column_index = u16::try_from(index)
                    .map_err(|_| OfficeError::XlsxRender("too many columns".to_owned()))?;
                worksheet
                    .write_number(total_row, column_index, sum)
                    .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
            }
        }
        validate_sheet(sheet, &rows, &mut issues);
    }
    let narrative = narrative_rows(schema, context, &mut issues);
    if !narrative.is_empty() {
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name("Narrative")
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        worksheet
            .set_column_width(0, 34.0)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        worksheet
            .set_column_width(1, 110.0)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        worksheet
            .write_string_with_format(0, 0, "Section", &header)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        worksheet
            .write_string_with_format(0, 1, "Response", &header)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        for (index, (title, value)) in narrative.iter().enumerate() {
            let row = u32::try_from(index + 1)
                .map_err(|_| OfficeError::XlsxRender("too many rows".to_owned()))?;
            let title_text = safe_text_cow(title.as_str());
            worksheet
                .write_string(row, 0, title_text.as_ref())
                .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
            worksheet
                .write_string(row, 1, value.as_str())
                .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        }
    }
    run_validations(schema, context, &mut issues);
    let buffer = workbook
        .save_to_buffer()
        .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
    Ok((buffer, issues))
}

fn build_cell_xml(reference: &str, style: Option<&str>, value: &CellInput) -> String {
    let style = style.map_or_else(String::new, |style| format!(" s=\"{style}\""));
    match value {
        CellInput::Text(text) => format!(
            "<c r=\"{reference}\"{style} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            crate::regulatory_docx::escape_docx_text(text)
        ),
        CellInput::Number(number) => format!("<c r=\"{reference}\"{style}><v>{number}</v></c>"),
        CellInput::Boolean(flag) => format!(
            "<c r=\"{reference}\"{style} t=\"b\"><v>{}</v></c>",
            u8::from(*flag)
        ),
    }
}

fn tag_attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("{name}=\"");
    let start = tag.find(&pattern)? + pattern.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

fn reference_column(reference: &str) -> u32 {
    reference
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .fold(0_u32, |value, character| {
            value * 26 + character.to_ascii_uppercase() as u32 - u32::from(b'A') + 1
        })
}

/// Replaces or inserts one cell in a worksheet XML string.
fn set_cell(xml: &str, row: u32, column: u32, value: Option<&CellInput>) -> String {
    let reference = format!("{}{row}", column_letters(column));
    let Some(open) = xml.find("<sheetData") else {
        return xml.to_owned();
    };
    let Some(open_end) = xml[open..].find('>').map(|offset| open + offset) else {
        return xml.to_owned();
    };
    let Some(close) = xml[open_end..]
        .find("</sheetData>")
        .map(|offset| open_end + offset)
    else {
        return xml.to_owned();
    };
    let data = &xml[open_end + 1..close];
    let mut rows: Vec<String> = Vec::new();
    let mut position = 0;
    while let Some(start) = data[position..].find("<row") {
        let start = position + start;
        let Some(end) = data[start..].find('>').map(|offset| start + offset) else {
            break;
        };
        if data[start..=end].ends_with("/>") {
            rows.push(data[start..=end].to_owned());
            position = end + 1;
            continue;
        }
        let Some(row_close) = data[end..].find("</row>").map(|offset| end + offset) else {
            break;
        };
        rows.push(data[start..row_close + 6].to_owned());
        position = row_close + 6;
    }
    let mut target = rows
        .iter()
        .find(|tag| {
            tag_attribute(tag, "r").and_then(|value| value.parse::<u32>().ok()) == Some(row)
        })
        .cloned()
        .unwrap_or_else(|| format!("<row r=\"{row}\"></row>"));
    let style = {
        let cells = target.clone();
        let mut style = None;
        let mut search = 0;
        while let Some(start) = cells[search..].find("<c ") {
            let start = search + start;
            let Some(tag_end) = cells[start..].find('>').map(|offset| start + offset) else {
                break;
            };
            let tag = &cells[start..tag_end];
            if tag_attribute(tag, "r") == Some(reference.as_str()) {
                style = tag_attribute(tag, "s").map(str::to_owned);
                break;
            }
            search = tag_end + 1;
        }
        style
    };
    let new_cell = value.map(|value| build_cell_xml(&reference, style.as_deref(), value));
    let mut replaced = false;
    let mut search = 0;
    while let Some(start) = target[search..].find("<c ") {
        let start = search + start;
        let Some(tag_end) = target[start..].find('>').map(|offset| start + offset) else {
            break;
        };
        let tag = &target[start..tag_end];
        if tag_attribute(tag, "r") == Some(reference.as_str()) {
            let replacement = new_cell
                .clone()
                .unwrap_or_else(|| format!("<c r=\"{reference}\"/>"));
            if target[start..=tag_end].ends_with("/>") {
                target.replace_range(start..=tag_end, &replacement);
            } else if let Some(close_at) = target[tag_end..]
                .find("</c>")
                .map(|offset| tag_end + offset)
            {
                target.replace_range(start..close_at + 4, &replacement);
            }
            replaced = true;
            break;
        }
        search = tag_end + 1;
    }
    if !replaced {
        if let Some(cell) = new_cell {
            let open_row = target.find('>').unwrap_or(target.len().saturating_sub(1));
            let body_end = target.rfind("</row>").unwrap_or(target.len());
            let body = &target[open_row + 1..body_end];
            let mut insert_at = body_end;
            let mut position = 0;
            while let Some(start) = body[position..].find("<c ") {
                let start = position + start;
                let Some(tag_end) = body[start..].find('>').map(|offset| start + offset) else {
                    break;
                };
                let tag = &body[start..tag_end];
                if let Some(existing) = tag_attribute(tag, "r") {
                    if reference_column(existing) > column {
                        insert_at = open_row + 1 + start;
                        break;
                    }
                }
                position = tag_end + 1;
            }
            target.insert_str(insert_at, &cell);
        }
    }
    let mut result = String::with_capacity(xml.len() + 64);
    result.push_str(&xml[..open_end + 1]);
    let mut found = false;
    for tag in &mut rows {
        if tag_attribute(tag, "r").and_then(|value| value.parse::<u32>().ok()) == Some(row) {
            *tag = target.clone();
            found = true;
        }
    }
    if !found {
        rows.push(target);
        rows.sort_by_key(|tag| {
            tag_attribute(tag, "r")
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(u32::MAX)
        });
    }
    for tag in &rows {
        result.push_str(tag);
    }
    result.push_str(&xml[close..]);
    result
}

/// `renderRegulatoryWorkbook` for a template-backed schema.
///
/// # Errors
/// [`OfficeError`] when the template cannot be read or the zip cannot be rebuilt.
pub fn render_template_workbook(
    schema: &WorkbookSchema,
    context: &WorkbookRenderContext,
    template: &WorkbookTemplate,
    binding: Option<&XlsxTemplateBinding>,
) -> Result<(Vec<u8>, Vec<TemplateIssue>), OfficeError> {
    let mut issues = crate::template::template_binding_required(binding);
    if issues
        .first()
        .is_some_and(|issue| issue.rule == "template-binding")
    {
        return Ok((Vec::new(), issues));
    }
    let Some(binding) = binding else {
        return Ok((Vec::new(), issues));
    };
    let mut sheets: BTreeMap<String, String> = BTreeMap::new();
    for sheet_binding in &binding.sheets {
        let Some(schema_sheet) = schema
            .sheets
            .iter()
            .find(|sheet| sheet.name == sheet_binding.name)
        else {
            issues.push(TemplateIssue {
                path: format!("/template/{}", sheet_binding.name),
                rule: "template".to_owned(),
                message: "Mapped sheet is missing from the workbook or workbook schema".to_owned(),
                actual: None,
            });
            continue;
        };
        let Some(xml) = template.sheet_xml(&sheet_binding.name) else {
            issues.push(TemplateIssue {
                path: format!("/template/{}", sheet_binding.name),
                rule: "template".to_owned(),
                message: "Mapped sheet is missing from the workbook or workbook schema".to_owned(),
                actual: None,
            });
            continue;
        };
        let rows = context
            .rows
            .get(&schema_sheet.rows.repeat_over)
            .cloned()
            .unwrap_or_default();
        let anchor = template.resolve_anchor(
            sheet_binding
                .range_name
                .as_deref()
                .or(sheet_binding.table_name.as_deref()),
            None,
            None,
            sheet_binding.data_start_row,
        );
        let data_start = sheet_binding
            .data_start_row
            .or_else(|| anchor.map(|(row, _)| row))
            .unwrap_or(2);
        let range_end = sheet_binding
            .range_name
            .as_deref()
            .or(sheet_binding.table_name.as_deref())
            .and_then(|name| template.defined_names.get(name))
            .and_then(|ranges| ranges.first())
            .and_then(|range| crate::template::parse_xlsx_range(range));
        let available = range_end.map_or_else(
            || u32::try_from(rows.len()).unwrap_or(0),
            |range| range.end_row.saturating_sub(data_start) + 1,
        );
        if u32::try_from(rows.len()).unwrap_or(u32::MAX) > available {
            issues.push(TemplateIssue {
                path: format!("/template/{}", sheet_binding.name),
                rule: "template-range".to_owned(),
                message: format!(
                    "The template range has {available} data row(s) but {} are required",
                    rows.len()
                ),
                actual: None,
            });
        }
        let mut updates: Vec<(u32, u32, Option<CellInput>)> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let target_row = data_start + u32::try_from(index).unwrap_or(0);
            for (column_index, column) in sheet_binding.columns.iter().enumerate() {
                let schema_column = schema_sheet
                    .columns
                    .iter()
                    .find(|entry| entry.key == column.key)
                    .cloned()
                    .unwrap_or(WorkbookColumn {
                        key: column.key.clone(),
                        header: column.header.clone().unwrap_or_else(|| column.key.clone()),
                        kind: column.kind.clone().unwrap_or_else(|| "string".to_owned()),
                        required: false,
                        width: None,
                        number_format: None,
                        list: Vec::new(),
                    });
                let anchor = template.resolve_anchor(
                    column.named_range.as_deref(),
                    None,
                    column.column.as_deref(),
                    Some(data_start),
                );
                let target_column = anchor
                    .map(|(_, column)| column)
                    .unwrap_or_else(|| u32::try_from(column_index + 1).unwrap_or(1));
                let cell = cell_for(&schema_column, row.get(&column.key));
                updates.push((target_row, target_column, cell));
            }
        }
        for total in &sheet_binding.totals {
            let anchor = template.resolve_anchor(
                total.named_range.as_deref(),
                None,
                None,
                Some(
                    total
                        .row
                        .unwrap_or(data_start + u32::try_from(rows.len()).unwrap_or(0)),
                ),
            );
            let Some((row, column)) = anchor else {
                continue;
            };
            let column_index = sheet_binding
                .columns
                .iter()
                .position(|entry| entry.key == total.column);
            let column = if total.named_range.is_some() {
                column
            } else {
                column_index.map_or(column, |index| column + u32::try_from(index).unwrap_or(0))
            };
            let sum = sum_column(&rows, &total.column).to_f64().unwrap_or(0.0);
            updates.push((row, column, Some(CellInput::Number(sum))));
        }
        let mut updated = xml.to_owned();
        for (row, column, value) in updates {
            updated = set_cell(&updated, row, column, value.as_ref());
        }
        sheets.insert(sheet_binding.name.clone(), updated);
        validate_sheet(schema_sheet, &rows, &mut issues);
    }
    for narrative_binding in &binding.narrative {
        let named_range_parsed = narrative_binding
            .named_range
            .as_deref()
            .and_then(|name| template.defined_names.get(name))
            .and_then(|ranges| {
                ranges
                    .iter()
                    .find_map(|range| crate::template::parse_xlsx_range(range))
            });
        let cell_parsed = narrative_binding
            .cell
            .as_deref()
            .and_then(crate::template::parse_xlsx_range);
        let qualified_sheet = named_range_parsed
            .as_ref()
            .or(cell_parsed.as_ref())
            .map(|parsed| parsed.sheet_name.as_str());
        let target_sheet_name = match qualified_sheet {
            Some(name) if template.sheet_xml(name).is_some() => Some(name.to_owned()),
            Some(_) => None,
            None => template
                .analysis
                .sheets
                .iter()
                .find(|sheet| template.sheet_xml(&sheet.name).is_some())
                .map(|sheet| sheet.name.clone()),
        };
        let Some(sheet_name) = target_sheet_name else {
            issues.push(TemplateIssue {
                path: format!("/template/narrative/{}", narrative_binding.key),
                rule: "template".to_owned(),
                message: "Narrative anchor is missing".to_owned(),
                actual: None,
            });
            continue;
        };
        let Some((row, column)) = template.resolve_anchor(
            narrative_binding.named_range.as_deref(),
            narrative_binding.cell.as_deref(),
            None,
            None,
        ) else {
            issues.push(TemplateIssue {
                path: format!("/template/narrative/{}", narrative_binding.key),
                rule: "template".to_owned(),
                message: "Narrative anchor is missing".to_owned(),
                actual: None,
            });
            continue;
        };
        let Some(xml) = sheets
            .get(&sheet_name)
            .map(String::as_str)
            .or_else(|| template.sheet_xml(&sheet_name))
        else {
            issues.push(TemplateIssue {
                path: format!("/template/narrative/{}", narrative_binding.key),
                rule: "template".to_owned(),
                message: "Narrative anchor is missing".to_owned(),
                actual: None,
            });
            continue;
        };
        let value = context
            .narrative
            .get(&narrative_binding.key)
            .map_or_else(String::new, |value| safe_text(value));
        let updated = set_cell(xml, row, column, Some(&CellInput::Text(value)));
        sheets.insert(sheet_name, updated);
    }
    run_validations(schema, context, &mut issues);
    let bytes = crate::template::rewrite_zip(template, &sheets)?;
    Ok((bytes, issues))
}

/// `renderRegulatoryWorkbook`: picks the template or generated path.
///
/// # Errors
/// [`OfficeError`] when the workbook cannot be written.
pub fn render_regulatory_workbook(
    schema: &WorkbookSchema,
    context: &WorkbookRenderContext,
    template: Option<&WorkbookTemplate>,
    binding: Option<&XlsxTemplateBinding>,
) -> Result<(Vec<u8>, Vec<TemplateIssue>), OfficeError> {
    if let Some(template) = template {
        if template.analysis.security.zip_bomb {
            return Ok((
                Vec::new(),
                vec![TemplateIssue {
                    path: "/".to_owned(),
                    rule: "zip-bomb".to_owned(),
                    message: "The uncompressed workbook is too large".to_owned(),
                    actual: None,
                }],
            ));
        }
        let has_forbidden = !template.analysis.security.forbidden.is_empty()
            || template.analysis.security.macros
            || template.analysis.security.external_links
            || template.analysis.security.ole_objects
            || template
                .entries
                .keys()
                .any(|name| crate::template::is_forbidden_entry(name));
        if has_forbidden {
            return Ok((
                Vec::new(),
                vec![TemplateIssue {
                    path: "/".to_owned(),
                    rule: "security".to_owned(),
                    message: "Macro-bearing or forbidden-entry workbooks are not allowed"
                        .to_owned(),
                    actual: None,
                }],
            ));
        }
        if schema.mode == "TEMPLATE" {
            return render_template_workbook(schema, context, template, binding);
        }
    }
    render_generated_workbook(schema, context)
}

/// `templateBindingRequired` (re-exported for the route).
#[must_use]
pub fn template_binding_required(binding: Option<&XlsxTemplateBinding>) -> Vec<TemplateIssue> {
    crate::template::template_binding_required(binding)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> WorkbookSchema {
        WorkbookSchema {
            schema_version: 1,
            mode: "GENERATED".to_owned(),
            sheets: vec![WorkbookSheet {
                name: "Payments".to_owned(),
                order: 0,
                columns: vec![
                    WorkbookColumn {
                        key: "rail".to_owned(),
                        header: "Rail".to_owned(),
                        kind: "string".to_owned(),
                        required: true,
                        width: None,
                        number_format: None,
                        list: Vec::new(),
                    },
                    WorkbookColumn {
                        key: "attempts".to_owned(),
                        header: "Attempts".to_owned(),
                        kind: "number".to_owned(),
                        required: false,
                        width: None,
                        number_format: None,
                        list: Vec::new(),
                    },
                ],
                rows: WorkbookRows {
                    repeat_over: "aggregates.paymentRails".to_owned(),
                },
                totals: vec![WorkbookTotal {
                    column: "attempts".to_owned(),
                    function: "sum".to_owned(),
                }],
            }],
            narrative_sections: vec![WorkbookNarrativeSection {
                key: "riskAssessment".to_owned(),
                title: "Risk assessment".to_owned(),
                required: true,
                max_length: None,
            }],
            validations: vec![WorkbookValidation {
                id: "v1".to_owned(),
                kind: "ROW_COUNT".to_owned(),
                context_path: None,
                column: None,
                value: Some(ValidationValue::Number(2.0)),
            }],
        }
    }

    #[test]
    fn generated_rows_totals_and_narrative_are_written() {
        let context = WorkbookRenderContext {
            rows: BTreeMap::from([(
                "aggregates.paymentRails".to_owned(),
                vec![
                    BTreeMap::from([
                        ("rail".to_owned(), CellInput::Text("edfali".to_owned())),
                        ("attempts".to_owned(), CellInput::Number(2.0)),
                    ]),
                    BTreeMap::from([
                        ("rail".to_owned(), CellInput::Text("=cmd".to_owned())),
                        ("attempts".to_owned(), CellInput::Number(3.0)),
                    ]),
                ],
            )]),
            narrative: BTreeMap::from([("riskAssessment".to_owned(), "low".to_owned())]),
            validation_values: BTreeMap::new(),
            validation_present: BTreeMap::new(),
        };
        let (bytes, issues) = render_generated_workbook(&schema(), &context).expect("render");
        assert!(issues.is_empty(), "{issues:?}");
        assert!(!bytes.is_empty());
        assert_eq!(safe_text("=cmd"), "'=cmd");
        assert_eq!(safe_text("text"), "text");
        assert_eq!(excel_serial("2026-11-02").expect("serial"), 46328.0);
    }

    #[test]
    fn missing_required_and_row_count_are_issues() {
        let context = WorkbookRenderContext::default();
        let (_, issues) = render_generated_workbook(&schema(), &context).expect("render");
        assert!(issues.iter().any(|issue| issue.rule == "ROW_COUNT"));
        assert!(issues.iter().any(|issue| issue.rule == "required"));
    }

    #[test]
    fn template_binding_requires_mapped_sheets() {
        let issues = template_binding_required(None);
        assert_eq!(issues[0].rule, "template-binding");
        let binding = XlsxTemplateBinding {
            mode: "TEMPLATE".to_owned(),
            sheets: vec![XlsxTemplateSheetBinding {
                name: "Payments".to_owned(),
                table_name: None,
                range_name: None,
                header_row: None,
                data_start_row: Some(2),
                prototype_row: None,
                columns: vec![XlsxTemplateColumnBinding {
                    key: "rail".to_owned(),
                    header: None,
                    named_range: None,
                    column: Some("A".to_owned()),
                    kind: None,
                }],
                totals: Vec::new(),
            }],
            narrative: Vec::new(),
            named_ranges: Vec::new(),
        };
        assert!(template_binding_required(Some(&binding)).is_empty());
    }

    #[test]
    fn one_cell_is_replaced_and_inserted() {
        let xml = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData></worksheet>";
        let updated = set_cell(xml, 1, 2, Some(&CellInput::Text("x".to_owned())));
        assert!(updated.contains("<c r=\"B1\" t=\"inlineStr\">"));
        let updated = set_cell(&updated, 2, 1, Some(&CellInput::Number(5.0)));
        assert!(updated.contains("<row r=\"2\"><c r=\"A2\"><v>5</v></c></row>"));
        let updated = set_cell(&updated, 1, 2, None);
        assert!(updated.contains("<c r=\"B1\"/>"));
    }

    #[test]
    fn self_closing_cell_preserves_following_cells() {
        let xml = "<worksheet><sheetData><row r=\"2\"><c r=\"A2\" s=\"2\"/><c r=\"B2\" s=\"3\"><v>10</v></c></row></sheetData></worksheet>";
        let updated = set_cell(xml, 2, 1, Some(&CellInput::Text("ok".to_owned())));
        assert!(
            updated.contains(
                "<c r=\"A2\" s=\"2\" t=\"inlineStr\"><is><t xml:space=\"preserve\">ok</t></is></c>"
            ),
            "{updated}"
        );
        assert!(
            updated.contains("<c r=\"B2\" s=\"3\"><v>10</v></c>"),
            "{updated}"
        );

        let solo = "<worksheet><sheetData><row r=\"3\"><c r=\"A3\" s=\"1\"/></row></sheetData></worksheet>";
        let updated_solo = set_cell(solo, 3, 1, Some(&CellInput::Number(7.0)));
        assert!(
            updated_solo.contains("<c r=\"A3\" s=\"1\"><v>7</v></c>"),
            "{updated_solo}"
        );
    }

    #[test]
    fn template_narratives_preserve_table_data_earlier_narratives_and_sheet_qualifiers() {
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let files: [(&str, &str); 4] = [
            (
                "xl/workbook.xml",
                "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Payments\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Summary\" sheetId=\"2\" r:id=\"rId2\"/></sheets><definedNames><definedName name=\"SummaryNote\">Summary!$B$2</definedName></definedNames></workbook>",
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "<Relationships><Relationship Id=\"rId1\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Target=\"worksheets/sheet2.xml\"/></Relationships>",
            ),
            (
                "xl/worksheets/sheet1.xml",
                "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>header</v></c></row></sheetData></worksheet>",
            ),
            (
                "xl/worksheets/sheet2.xml",
                "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>summary</v></c></row></sheetData></worksheet>",
            ),
        ];
        for (name, content) in files {
            writer.start_file(name, options).expect("entry");
            writer.write_all(content.as_bytes()).expect("write");
        }
        let template =
            WorkbookTemplate::parse(&writer.finish().expect("zip").into_inner()).expect("parse");
        let mut tpl_schema = schema();
        tpl_schema.mode = "TEMPLATE".to_owned();
        tpl_schema.narrative_sections.clear();
        tpl_schema.validations.clear();
        let binding = XlsxTemplateBinding {
            mode: "TEMPLATE".to_owned(),
            sheets: vec![XlsxTemplateSheetBinding {
                name: "Payments".to_owned(),
                table_name: None,
                range_name: None,
                header_row: None,
                data_start_row: Some(2),
                prototype_row: None,
                columns: vec![XlsxTemplateColumnBinding {
                    key: "rail".to_owned(),
                    header: None,
                    named_range: None,
                    column: Some("A".to_owned()),
                    kind: None,
                }],
                totals: Vec::new(),
            }],
            narrative: vec![
                XlsxTemplateNarrativeBinding {
                    key: "n1".to_owned(),
                    named_range: None,
                    cell: Some("C2".to_owned()),
                },
                XlsxTemplateNarrativeBinding {
                    key: "n2".to_owned(),
                    named_range: None,
                    cell: Some("D2".to_owned()),
                },
                XlsxTemplateNarrativeBinding {
                    key: "n3".to_owned(),
                    named_range: Some("SummaryNote".to_owned()),
                    cell: None,
                },
            ],
            named_ranges: Vec::new(),
        };
        let context = WorkbookRenderContext {
            rows: BTreeMap::from([(
                "aggregates.paymentRails".to_owned(),
                vec![BTreeMap::from([(
                    "rail".to_owned(),
                    CellInput::Text("edfali".to_owned()),
                )])],
            )]),
            narrative: BTreeMap::from([
                ("n1".to_owned(), "first".to_owned()),
                ("n2".to_owned(), "second".to_owned()),
                ("n3".to_owned(), "on-summary".to_owned()),
            ]),
            validation_values: BTreeMap::new(),
            validation_present: BTreeMap::new(),
        };
        let (bytes, issues) =
            render_regulatory_workbook(&tpl_schema, &context, Some(&template), Some(&binding))
                .expect("render");
        assert!(issues.is_empty(), "{issues:?}");
        let out = WorkbookTemplate::parse(&bytes).expect("reparse");
        let payments_xml = out.sheet_xml("Payments").expect("payments xml");
        assert!(payments_xml.contains("edfali"), "{payments_xml}");
        assert!(payments_xml.contains("first"), "{payments_xml}");
        assert!(payments_xml.contains("second"), "{payments_xml}");
        assert!(!payments_xml.contains("on-summary"), "{payments_xml}");
        let summary_xml = out.sheet_xml("Summary").expect("summary xml");
        assert!(summary_xml.contains("on-summary"), "{summary_xml}");
    }

    #[test]
    fn render_regulatory_workbook_rejects_case_insensitive_forbidden_and_zip_bomb() {
        let mut tpl = WorkbookTemplate {
            analysis: crate::template::XlsxTemplateAnalysis {
                sheets: Vec::new(),
                named_ranges: Vec::new(),
                cell_count: 0,
                formula_count: 0,
                security: crate::template::TemplateSecurity {
                    macros: false,
                    external_links: false,
                    ole_objects: false,
                    zip_bomb: false,
                    forbidden: Vec::new(),
                },
                issues: Vec::new(),
            },
            entries: BTreeMap::from([("xl/VBAPROJECT.BIN".to_owned(), b"x".to_vec())]),
            sheet_parts: BTreeMap::new(),
            defined_names: BTreeMap::new(),
        };
        let (bytes, issues) = render_regulatory_workbook(
            &schema(),
            &WorkbookRenderContext::default(),
            Some(&tpl),
            None,
        )
        .expect("render");
        assert!(bytes.is_empty());
        assert_eq!(issues[0].rule, "security");

        tpl.entries.clear();
        tpl.analysis.security.forbidden = vec!["xl/externalLinks/".to_owned()];
        let (bytes, issues) = render_regulatory_workbook(
            &schema(),
            &WorkbookRenderContext::default(),
            Some(&tpl),
            None,
        )
        .expect("render");
        assert!(bytes.is_empty());
        assert_eq!(issues[0].rule, "security");

        tpl.analysis.security.forbidden.clear();
        tpl.analysis.security.zip_bomb = true;
        let (bytes, issues) = render_regulatory_workbook(
            &schema(),
            &WorkbookRenderContext::default(),
            Some(&tpl),
            None,
        )
        .expect("render");
        assert!(bytes.is_empty());
        assert_eq!(issues[0].rule, "zip-bomb");
    }

    #[test]
    fn sum_column_and_safe_text_are_exact_and_comprehensive() {
        let rows: Vec<BTreeMap<String, CellInput>> = (0..10)
            .flat_map(|_| {
                [
                    BTreeMap::from([("amount".to_owned(), CellInput::Text("0.1000".to_owned()))]),
                    BTreeMap::from([("amount".to_owned(), CellInput::Text("0.2000".to_owned()))]),
                ]
            })
            .collect();
        assert_eq!(
            sum_column(&rows, "amount"),
            Decimal::from_str("3.0000").expect("decimal")
        );
        assert_eq!(safe_text("\t=1"), "'\t=1");
        assert_eq!(safe_text("\r+1"), "'\r+1");
        assert_eq!(safe_text("  =1"), "'  =1");
        assert_eq!(safe_text("\n@SUM"), "'\n@SUM");
        assert_eq!(safe_text("-1+1"), "'-1+1");
        assert!(matches!(safe_text_cow("plain"), Cow::Borrowed("plain")));
        assert!(matches!(safe_text_cow(""), Cow::Borrowed("")));
    }
}
