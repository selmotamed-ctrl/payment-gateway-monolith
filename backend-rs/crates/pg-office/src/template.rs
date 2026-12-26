//! XLSX template analysis (`core-back/lib/xlsx/template.ts`).
//!
//! An uploaded workbook template is untrusted: the analyzer rejects a zip bomb, macro-enabled
//! workbooks, external links, OLE objects and custom UI, then reads the workbook metadata with a
//! small tag scanner (no spreadsheet parser, no `exceljs`). The scan produces the same
//! `XlsxTemplateAnalysis` the TypeScript route returns and the named-range/cell anchors the
//! template renderer needs.
//!
//! The scanner is deliberately narrow: it only understands the well-formed XML Excel itself
//! writes (`<workbook>`, `<sheets>`, `<definedNames>`, `<sheetData>`, `<c>`). A malformed archive
//! becomes an `issues` entry instead of a panic, matching the TypeScript error messages.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::OfficeError;

/// The compressed limit (`MAX_COMPRESSED_BYTES`).
pub const MAX_COMPRESSED_BYTES: usize = 20 * 1024 * 1024;
/// The uncompressed limit (`MAX_UNCOMPRESSED_BYTES`).
pub const MAX_UNCOMPRESSED_BYTES: u64 = 100 * 1024 * 1024;
/// The sheet limit.
pub const MAX_SHEETS: usize = 100;
/// The cell limit.
pub const MAX_CELLS: u64 = 1_000_000;

const FORBIDDEN_ENTRIES: [&str; 6] = [
    "vbaProject.bin",
    "xl/externalLinks/",
    "xl/connections.xml",
    "xl/embeddings/",
    "xl/oleObject",
    "customUI/",
];

const FORBIDDEN_ENTRIES_LOWER: [&str; 6] = [
    "vbaproject.bin",
    "xl/externallinks/",
    "xl/connections.xml",
    "xl/embeddings/",
    "xl/oleobject",
    "customui/",
];

const MAX_ZIP_ENTRIES: usize = 4_096;

/// Returns `true` when a zip entry name matches any forbidden OOXML part (case-insensitive).
pub(crate) fn is_forbidden_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    FORBIDDEN_ENTRIES_LOWER
        .iter()
        .any(|entry| lower.contains(*entry))
}

/// Reads at most `remaining + 1` bytes from `reader`, returning `Ok(None)` when the decompressed
/// stream exceeds `remaining` so attacker-controlled ZIP headers can never trigger an OOM.
fn read_entry_bounded(reader: &mut impl Read, remaining: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut content = Vec::new();
    reader
        .take(remaining.saturating_add(1))
        .read_to_end(&mut content)?;
    if u64::try_from(content.len()).unwrap_or(u64::MAX) > remaining {
        return Ok(None);
    }
    Ok(Some(content))
}

/// One validation issue (`ValidationIssue` of the reporting types).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateIssue {
    /// JSON pointer.
    pub path: String,
    /// The rule id (`zip`, `security`, `sheets`, `cells`, `workbook`, ...).
    pub rule: String,
    /// Human-readable text.
    pub message: String,
    /// The offending value, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
}

impl TemplateIssue {
    fn new(path: &str, rule: &str, message: impl Into<String>) -> Self {
        Self {
            path: path.to_owned(),
            rule: rule.to_owned(),
            message: message.into(),
            actual: None,
        }
    }
}

/// One worksheet summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSheetSummary {
    /// Sheet name.
    pub name: String,
    /// Highest row with a value (or the `<dimension>` extent).
    pub row_count: u32,
    /// Highest column with a value.
    pub column_count: u32,
    /// Merged ranges.
    pub merged_cells: u32,
    /// Cells carrying a formula.
    pub formula_count: u32,
}

/// One defined name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateNamedRange {
    /// Defined name.
    pub name: String,
    /// Range references (`Sheet!$A$1:$B$2`).
    pub ranges: Vec<String>,
}

/// `XlsxTemplateAnalysis["security"]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSecurity {
    /// A `vbaProject.bin` entry exists.
    pub macros: bool,
    /// An `xl/externalLinks/` entry exists.
    pub external_links: bool,
    /// OLE objects/embeddings exist.
    pub ole_objects: bool,
    /// The uncompressed size exceeds the limit.
    pub zip_bomb: bool,
    /// The forbidden entries found.
    pub forbidden: Vec<String>,
}

/// The TypeScript `XlsxTemplateAnalysis`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxTemplateAnalysis {
    /// Sheet summaries.
    pub sheets: Vec<TemplateSheetSummary>,
    /// Defined names.
    pub named_ranges: Vec<TemplateNamedRange>,
    /// Total cell count.
    pub cell_count: u64,
    /// Total formula count.
    pub formula_count: u64,
    /// Security flags.
    pub security: TemplateSecurity,
    /// Problems found while analysing.
    pub issues: Vec<TemplateIssue>,
}

/// A parsed cell range (`Sheet!$A$1:$B$2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRange {
    /// Sheet name.
    pub sheet_name: String,
    /// First row (1-based).
    pub start_row: u32,
    /// First column (1-based).
    pub start_column: u32,
    /// Last row.
    pub end_row: u32,
    /// Last column.
    pub end_column: u32,
}

fn column_index(letters: &str) -> Option<u32> {
    let mut value: u32 = 0;
    let mut seen = false;
    for character in letters.chars() {
        if !character.is_ascii_alphabetic() {
            return None;
        }
        seen = true;
        value = value
            .checked_mul(26)?
            .checked_add(character.to_ascii_uppercase() as u32 - u32::from(b'A') + 1)?;
    }
    seen.then_some(value)
}

/// `parseXlsxRange`.
#[must_use]
pub fn parse_xlsx_range(range: &str) -> Option<ParsedRange> {
    let trimmed = range.trim();
    let (sheet, body) = trimmed.rsplit_once('!')?;
    let sheet = sheet.strip_prefix('\'').unwrap_or(sheet);
    let sheet = sheet.strip_suffix('\'').unwrap_or(sheet);
    let sheet = sheet.replace("''", "'");
    if sheet.is_empty() {
        return None;
    }
    let (start, end) = match body.split_once(':') {
        Some((start, end)) => (start, Some(end)),
        None => (body, None),
    };
    let (start_column, start_row) = split_cell(start)?;
    let (end_column, end_row) = match end {
        Some(end) => split_cell(end)?,
        None => (start_column, start_row),
    };
    Some(ParsedRange {
        sheet_name: sheet,
        start_row,
        start_column,
        end_row,
        end_column,
    })
}

fn split_cell(cell: &str) -> Option<(u32, u32)> {
    let cell = cell.trim();
    let cell = cell.strip_prefix('$').unwrap_or(cell);
    let letters_len = cell
        .char_indices()
        .take_while(|(_, character)| character.is_ascii_alphabetic())
        .count();
    if letters_len == 0 {
        return None;
    }
    let letters = &cell[..letters_len];
    let rest = cell[letters_len..]
        .strip_prefix('$')
        .unwrap_or(&cell[letters_len..]);
    let row_part = match rest.find([':', '$']) {
        Some(end) => &rest[..end],
        None => rest,
    };
    if row_part.is_empty() || !row_part.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let row = row_part.parse::<u32>().ok()?;
    let column = column_index(letters)?;
    (row > 0).then_some((column, row))
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let pattern = format!("{name}=\"");
    let start = tag.find(&pattern)? + pattern.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(decode_entities(&rest[..end]))
}

fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut output = Vec::new();
    let mut position = 0;
    while let Some(start) = xml[position..].find(&open) {
        let start = position + start;
        let after = &xml[start + open.len()..];
        if !after
            .chars()
            .next()
            .is_some_and(|character| character == ' ' || character == '>' || character == '/')
        {
            position = start + open.len();
            continue;
        }
        // A self-closing tag is its own tag body.
        let Some(open_end) = xml[start..].find('>').map(|offset| start + offset) else {
            break;
        };
        if xml[start..=open_end].ends_with("/>") {
            output.push(&xml[start..=open_end]);
            position = open_end + 1;
            continue;
        }
        let Some(close_at) = xml[open_end..].find(&close).map(|offset| open_end + offset) else {
            break;
        };
        output.push(&xml[start..close_at + close.len()]);
        position = close_at + close.len();
    }
    output
}

fn inner<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let start = tag.find(&open)?;
    let open_end = tag[start..].find('>')? + start;
    if tag[start..=open_end].ends_with("/>") {
        return Some("");
    }
    let content_start = open_end + 1;
    let end = tag[content_start..].find(&close)? + content_start;
    Some(&tag[content_start..end])
}

fn text_of(tag: &str) -> String {
    let without_tags = strip_tags(tag);
    decode_entities(without_tags.trim())
}

fn strip_tags(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut inside = false;
    for character in value.chars() {
        match character {
            '<' => inside = true,
            '>' => inside = false,
            other if !inside => output.push(other),
            _ => {}
        }
    }
    output
}

/// A parsed workbook template: the analysis plus the raw parts and anchors the renderer uses.
#[derive(Debug, Clone)]
pub struct WorkbookTemplate {
    /// The analysis the API returns.
    pub analysis: XlsxTemplateAnalysis,
    /// Every zip entry (original bytes).
    pub entries: BTreeMap<String, Vec<u8>>,
    /// Sheet name → worksheet XML part.
    pub sheet_parts: BTreeMap<String, String>,
    /// Defined name → ranges.
    pub defined_names: BTreeMap<String, Vec<String>>,
}

impl WorkbookTemplate {
    /// Parses an uploaded workbook without trusting it.
    ///
    /// # Errors
    /// [`OfficeError::XlsxTemplateUnreadable`] when the zip cannot be opened.
    pub fn parse(bytes: &[u8]) -> Result<Self, OfficeError> {
        let mut issues: Vec<TemplateIssue> = Vec::new();
        if bytes.len() > MAX_COMPRESSED_BYTES {
            issues.push(TemplateIssue::new("/", "size", "Template exceeds 20 MB"));
        }
        let reader = Cursor::new(bytes);
        let mut archive = match ZipArchive::new(reader) {
            Ok(archive) => archive,
            Err(_) => {
                issues.push(TemplateIssue::new(
                    "/",
                    "zip",
                    "The workbook is not a readable .xlsx zip archive",
                ));
                return Ok(Self {
                    analysis: XlsxTemplateAnalysis {
                        sheets: Vec::new(),
                        named_ranges: Vec::new(),
                        cell_count: 0,
                        formula_count: 0,
                        security: TemplateSecurity {
                            macros: false,
                            external_links: false,
                            ole_objects: false,
                            zip_bomb: false,
                            forbidden: Vec::new(),
                        },
                        issues: {
                            issues.push(TemplateIssue::new(
                                "/",
                                "workbook",
                                "Cannot parse workbook: invalid zip archive",
                            ));
                            issues
                        },
                    },
                    entries: BTreeMap::new(),
                    sheet_parts: BTreeMap::new(),
                    defined_names: BTreeMap::new(),
                });
            }
        };
        let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut total: u64 = 0;
        let mut zip_bomb = false;
        if archive.len() > MAX_ZIP_ENTRIES {
            zip_bomb = true;
        } else {
            for index in 0..archive.len() {
                let Ok(mut entry) = archive.by_index(index) else {
                    continue;
                };
                let Ok(name) = entry.name().map(std::borrow::Cow::into_owned) else {
                    continue;
                };
                let remaining = MAX_UNCOMPRESSED_BYTES.saturating_sub(total);
                let content = match read_entry_bounded(&mut entry, remaining) {
                    Ok(Some(content)) => content,
                    Ok(None) => {
                        zip_bomb = true;
                        break;
                    }
                    Err(_) => continue,
                };
                total = total.saturating_add(u64::try_from(content.len()).unwrap_or(u64::MAX));
                entries.insert(name, content);
            }
        }
        if zip_bomb || total > MAX_UNCOMPRESSED_BYTES {
            issues.push(TemplateIssue::new(
                "/",
                "zip-bomb",
                "The uncompressed workbook is too large",
            ));
        }
        let forbidden: Vec<String> = FORBIDDEN_ENTRIES
            .iter()
            .zip(FORBIDDEN_ENTRIES_LOWER.iter())
            .filter(|(_, lower_entry)| {
                entries
                    .keys()
                    .any(|name| name.to_ascii_lowercase().contains(*lower_entry))
            })
            .map(|(entry, _)| (*entry).to_owned())
            .collect();
        let macros = forbidden.iter().any(|entry| entry == "vbaProject.bin");
        let external_links = forbidden.iter().any(|entry| entry == "xl/externalLinks/");
        let ole_objects = forbidden
            .iter()
            .any(|entry| entry == "xl/embeddings/" || entry == "xl/oleObject");
        if !forbidden.is_empty() {
            issues.push(TemplateIssue::new(
                "/",
                "security",
                format!("Forbidden workbook entries: {}", forbidden.join(", ")),
            ));
        }
        let security = TemplateSecurity {
            macros,
            external_links,
            ole_objects,
            zip_bomb: zip_bomb || total > MAX_UNCOMPRESSED_BYTES,
            forbidden,
        };
        let workbook_xml = entries
            .get("xl/workbook.xml")
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
        let Some(workbook_xml) = workbook_xml else {
            return Ok(Self {
                analysis: XlsxTemplateAnalysis {
                    sheets: Vec::new(),
                    named_ranges: Vec::new(),
                    cell_count: 0,
                    formula_count: 0,
                    security,
                    issues: {
                        issues.push(TemplateIssue::new(
                            "/",
                            "workbook",
                            "Cannot parse workbook: xl/workbook.xml is missing",
                        ));
                        issues
                    },
                },
                entries,
                sheet_parts: BTreeMap::new(),
                defined_names: BTreeMap::new(),
            });
        };
        let relationships = entries
            .get("xl/_rels/workbook.xml.rels")
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default();
        let relationship_targets: BTreeMap<String, String> = tags(&relationships, "Relationship")
            .into_iter()
            .filter_map(|tag| {
                let id = attribute(tag, "Id")?;
                let target = attribute(tag, "Target")?;
                let target = target.trim_start_matches('/');
                // Workbook relationships are relative to `xl/`; absolute or already-prefixed
                // targets are kept as they are.
                let target = if target.starts_with("xl/") {
                    target.to_owned()
                } else {
                    format!("xl/{target}")
                };
                Some((id, target))
            })
            .collect();
        let mut defined_names: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if let Some(defined) = inner(&workbook_xml, "definedNames") {
            for tag in tags(defined, "definedName") {
                let Some(name) = attribute(tag, "name") else {
                    continue;
                };
                let ranges: Vec<String> = text_of(tag)
                    .split(',')
                    .map(str::trim)
                    .filter(|range| !range.is_empty())
                    .map(str::to_owned)
                    .collect();
                defined_names.entry(name).or_default().extend(ranges);
            }
        }
        let mut sheets: Vec<TemplateSheetSummary> = Vec::new();
        let mut sheet_parts: BTreeMap<String, String> = BTreeMap::new();
        let mut cell_count: u64 = 0;
        let mut formula_count: u64 = 0;
        let sheet_tags = inner(&workbook_xml, "sheets")
            .map(|sheets| tags(sheets, "sheet"))
            .unwrap_or_default();
        for (index, tag) in sheet_tags.iter().enumerate() {
            let Some(name) = attribute(tag, "name") else {
                continue;
            };
            let relationship = attribute(tag, "r:id");
            let part_name = relationship
                .and_then(|id| relationship_targets.get(&id).cloned())
                .or_else(|| Some(format!("xl/worksheets/sheet{}.xml", index + 1)));
            let xml = part_name
                .as_ref()
                .and_then(|part| entries.get(part))
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
            let Some(xml) = xml else {
                sheets.push(TemplateSheetSummary {
                    name,
                    row_count: 0,
                    column_count: 0,
                    merged_cells: 0,
                    formula_count: 0,
                });
                continue;
            };
            if let Some(part) = part_name {
                sheet_parts.insert(name.clone(), format!("{part}\u{0}{xml}"));
            }
            let (rows, columns) = sheet_extent(&xml);
            let merged_cells = xml
                .matches("<mergeCell ")
                .count()
                .try_into()
                .unwrap_or(u32::MAX);
            let formulas = xml
                .matches("<f>")
                .count()
                .saturating_add(xml.matches("<f ").count())
                .try_into()
                .unwrap_or(u32::MAX);
            cell_count = cell_count.saturating_add(u64::from(rows) * u64::from(columns));
            formula_count = formula_count.saturating_add(u64::from(formulas));
            sheets.push(TemplateSheetSummary {
                name,
                row_count: rows,
                column_count: columns,
                merged_cells,
                formula_count: formulas,
            });
        }
        if sheets.len() > MAX_SHEETS {
            issues.push(TemplateIssue::new(
                "/",
                "sheets",
                format!("Workbook has more than {MAX_SHEETS} sheets"),
            ));
        }
        if cell_count > MAX_CELLS {
            issues.push(TemplateIssue::new(
                "/",
                "cells",
                format!("Workbook has more than {MAX_CELLS} cells"),
            ));
        }
        let named_ranges: Vec<TemplateNamedRange> = defined_names
            .iter()
            .map(|(name, ranges)| TemplateNamedRange {
                name: name.clone(),
                ranges: ranges.clone(),
            })
            .collect();
        Ok(Self {
            analysis: XlsxTemplateAnalysis {
                sheets,
                named_ranges,
                cell_count,
                formula_count,
                security,
                issues,
            },
            entries,
            sheet_parts,
            defined_names,
        })
    }

    /// The worksheet XML part for a sheet name.
    #[must_use]
    pub fn sheet_xml(&self, name: &str) -> Option<&str> {
        self.sheet_parts
            .get(name)
            .and_then(|value| value.split_once('\u{0}'))
            .map(|(_, xml)| xml)
    }

    /// The part name of a worksheet.
    #[must_use]
    pub fn sheet_part(&self, name: &str) -> Option<&str> {
        self.sheet_parts
            .get(name)
            .and_then(|value| value.split_once('\u{0}'))
            .map(|(part, _)| part)
    }

    /// `resolveTemplateAnchor`.
    #[must_use]
    pub fn resolve_anchor(
        &self,
        named_range: Option<&str>,
        cell: Option<&str>,
        column: Option<&str>,
        row: Option<u32>,
    ) -> Option<(u32, u32)> {
        if let Some(name) = named_range {
            if let Some(range) = self
                .defined_names
                .get(name)
                .and_then(|ranges| ranges.iter().find_map(|range| parse_xlsx_range(range)))
            {
                return Some((range.start_row, range.start_column));
            }
        }
        if let Some(cell) = cell {
            if let Some(parsed) = parse_xlsx_range(cell) {
                return Some((parsed.start_row, parsed.start_column));
            }
            // A bare cell such as `C4` has no sheet qualifier; accept it too.
            if let Some((column, row)) = split_cell(cell) {
                return Some((row, column));
            }
        }
        if let Some(column) = column {
            let column = column_index(column)?;
            return Some((row.unwrap_or(1), column));
        }
        row.map(|row| (row, 1))
    }
}

fn sheet_extent(xml: &str) -> (u32, u32) {
    if let Some(dimension) = tags(xml, "dimension")
        .into_iter()
        .next()
        .and_then(|tag| attribute(tag, "ref"))
        .and_then(|range| parse_xlsx_range(&format!("S!{range}")))
    {
        return (dimension.end_row, dimension.end_column);
    }
    let mut rows = 0;
    let mut columns = 0;
    for tag in tags(xml, "c") {
        if let Some(reference) = attribute(tag, "r") {
            if let Some(parsed) = split_cell(&reference) {
                rows = rows.max(parsed.1);
                columns = columns.max(parsed.0);
            }
        }
    }
    (rows, columns)
}

/// `analyzeWorkbookTemplate`.
///
/// # Errors
/// [`OfficeError::XlsxTemplateUnreadable`] only for an internal writer failure; malformed archives
/// are reported in `issues`.
pub fn analyze_workbook_template(bytes: &[u8]) -> Result<XlsxTemplateAnalysis, OfficeError> {
    Ok(WorkbookTemplate::parse(bytes)?.analysis)
}

/// `templateBindingRequired`.
#[must_use]
pub fn template_binding_required(
    binding: Option<&crate::regulatory_workbook::XlsxTemplateBinding>,
) -> Vec<TemplateIssue> {
    match binding {
        Some(binding) if binding.mode == "TEMPLATE" && !binding.sheets.is_empty() => Vec::new(),
        _ => vec![TemplateIssue::new(
            "/",
            "template-binding",
            "A template binding with at least one mapped sheet is required",
        )],
    }
}

/// Rebuilds a zip, replacing the worksheet parts that changed.
///
/// # Errors
/// [`OfficeError::XlsxTemplateUnreadable`] when the archive cannot be written.
pub fn rewrite_zip(
    template: &WorkbookTemplate,
    changed_sheets: &BTreeMap<String, String>,
) -> Result<Vec<u8>, OfficeError> {
    let buffer = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(buffer);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let mut replaced: BTreeMap<&str, &str> = BTreeMap::new();
    for (sheet, xml) in changed_sheets {
        if let Some(part) = template.sheet_part(sheet) {
            replaced.insert(part, xml);
        }
    }
    for (name, content) in &template.entries {
        let bytes = replaced
            .get(name.as_str())
            .map_or(content.as_slice(), |xml| xml.as_bytes());
        writer
            .start_file(name, options)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
        writer
            .write_all(bytes)
            .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
    }
    let bytes = writer
        .finish()
        .map_err(|error| OfficeError::XlsxRender(error.to_string()))?;
    Ok(bytes.into_inner())
}

/// Converts a 1-based column number to Excel letters.
#[must_use]
pub fn column_letters(mut column: u32) -> String {
    let mut output = String::new();
    while column > 0 {
        let remainder = (column - 1) % 26;
        output.insert(0, char::from(b'A' + u8::try_from(remainder).unwrap_or(0)));
        column = (column - 1) / 26;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_template() -> Vec<u8> {
        let buffer = Cursor::new(Vec::new());
        let mut writer = ZipWriter::new(buffer);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let files: [(&str, &str); 4] = [
            (
                "[Content_Types].xml",
                "<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>",
            ),
            (
                "xl/workbook.xml",
                "<?xml version=\"1.0\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Payments\" sheetId=\"1\" r:id=\"rId1\"/></sheets><definedNames><definedName name=\"PaymentsTable\">Payments!$A$1:$C$10</definedName></definedNames></workbook>",
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>",
            ),
            (
                "xl/worksheets/sheet1.xml",
                "<?xml version=\"1.0\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><dimension ref=\"A1:C3\"/><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData><mergeCells count=\"1\"><mergeCell ref=\"A1:C1\"/></mergeCells></worksheet>",
            ),
        ];
        for (name, content) in files {
            writer.start_file(name, options).expect("entry");
            writer.write_all(content.as_bytes()).expect("write");
        }
        writer.finish().expect("zip").into_inner()
    }

    #[test]
    fn ranges_parse_like_the_typescript_regex() {
        let range = parse_xlsx_range("'My Sheet'!$B$2:$D$9").expect("range");
        assert_eq!(range.sheet_name, "My Sheet");
        assert_eq!((range.start_row, range.start_column), (2, 2));
        assert_eq!((range.end_row, range.end_column), (9, 4));
        assert_eq!(
            parse_xlsx_range("Payments!A1").expect("single").sheet_name,
            "Payments".to_owned()
        );
        assert!(parse_xlsx_range("A1").is_none());
        assert!(parse_xlsx_range("not a range").is_none());
        assert_eq!(column_letters(28), "AB");
    }

    #[test]
    fn a_workbook_is_analysed_and_anchors_resolve() {
        let bytes = minimal_template();
        let template = WorkbookTemplate::parse(&bytes).expect("parse");
        assert_eq!(template.analysis.sheets.len(), 1);
        assert_eq!(template.analysis.sheets[0].name, "Payments");
        assert_eq!(template.analysis.sheets[0].row_count, 3);
        assert_eq!(template.analysis.sheets[0].column_count, 3);
        assert_eq!(template.analysis.sheets[0].merged_cells, 1);
        assert_eq!(template.analysis.named_ranges[0].name, "PaymentsTable");
        assert!(
            template.analysis.issues.is_empty(),
            "{:?}",
            template.analysis.issues
        );
        assert_eq!(
            template.resolve_anchor(Some("PaymentsTable"), None, None, None),
            Some((1, 1))
        );
        assert_eq!(
            template.resolve_anchor(None, Some("C4"), None, None),
            Some((4, 3))
        );
        assert_eq!(
            template.resolve_anchor(None, None, Some("D"), Some(2)),
            Some((2, 4))
        );
    }

    #[test]
    fn a_malformed_archive_is_an_issue_not_a_panic() {
        let analysis = analyze_workbook_template(b"not a zip").expect("analysis");
        assert!(analysis.sheets.is_empty());
        assert_eq!(analysis.issues[0].rule, "zip");
        assert_eq!(analysis.issues[1].rule, "workbook");
    }

    #[test]
    fn forbidden_entries_and_the_limits_are_reported() {
        let buffer = Cursor::new(Vec::new());
        let mut writer = ZipWriter::new(buffer);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer
            .start_file("xl/vbaProject.bin", options)
            .expect("entry");
        writer.write_all(b"macro").expect("write");
        writer
            .start_file("xl/workbook.xml", options)
            .expect("entry");
        writer
            .write_all(b"<workbook><sheets/></workbook>")
            .expect("write");
        let bytes = writer.finish().expect("zip").into_inner();
        let analysis = analyze_workbook_template(&bytes).expect("analysis");
        assert!(analysis.security.macros);
        assert!(analysis
            .security
            .forbidden
            .contains(&"vbaProject.bin".to_owned()));
        assert!(analysis.issues.iter().any(|issue| issue.rule == "security"));
    }

    #[test]
    fn template_binding_requires_a_mapped_sheet() {
        assert_eq!(
            template_binding_required(None)[0].rule,
            "template-binding".to_owned()
        );
    }

    #[test]
    fn read_entry_bounded_enforces_actual_decompressed_length() {
        let mut exact = Cursor::new(vec![b'a'; 10]);
        assert_eq!(
            read_entry_bounded(&mut exact, 10).expect("read").as_deref(),
            Some(&b"aaaaaaaaaa"[..])
        );

        let mut oversized = Cursor::new(vec![b'b'; 1024]);
        assert_eq!(read_entry_bounded(&mut oversized, 10).expect("read"), None);
        assert!(oversized.position() <= 11);
    }

    #[test]
    fn is_forbidden_entry_matches_case_insensitively() {
        assert!(is_forbidden_entry("xl/VBAPROJECT.BIN"));
        assert!(is_forbidden_entry("xl/ExternalLinks/externalLink1.xml"));
        assert!(is_forbidden_entry("customUI/customUI.xml"));
        assert!(!is_forbidden_entry("xl/worksheets/sheet1.xml"));
    }
}
