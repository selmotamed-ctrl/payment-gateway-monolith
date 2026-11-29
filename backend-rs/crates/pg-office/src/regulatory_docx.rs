//! Deterministic DOCX narrative writer (`core-back/lib/docx/regulatoryDocx.ts`).
//!
//! Renders the `DocxNarrativeSchema` (title, subtitle, narrative sections and tables) into the
//! minimal WordprocessingML package the TypeScript writer produces: `[Content_Types].xml`,
//! `_rels/.rels`, `word/document.xml`, `word/styles.xml` and `word/_rels/document.xml.rels`.
//!
//! The XML strings are byte-for-byte the TypeScript ones, so two writers produce the same
//! document parts (the zip container itself is not byte-stable across deflate implementations;
//! the golden tests compare the XML parts, as the task requires).
//!
//! The crate has no JSON dependency: the route resolves the stored context paths and passes a
//! [`DocxRenderContext`] (section key → text, rows path → table rows). A missing required section
//! is reported as a `REQUIRED_SECTION` issue and does not stop the render, exactly like the
//! TypeScript writer.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::OfficeError;
use crate::template::TemplateIssue;

/// `schemaVersion`.
pub const DOCX_NARRATIVE_SCHEMA_VERSION: u8 = 1;

fn default_schema_version() -> u8 {
    DOCX_NARRATIVE_SCHEMA_VERSION
}

fn default_mode() -> String {
    "DOCX".to_owned()
}

fn default_heading_level() -> u8 {
    1
}

/// `DocxNarrativeSection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxNarrativeSection {
    /// Narrative key.
    pub key: String,
    /// Heading text.
    pub title: String,
    /// 1, 2 or 3 (the TypeScript parser defaults an unknown value to 1).
    #[serde(default = "default_heading_level")]
    pub heading_level: u8,
    /// Context path (otherwise `narrative[key]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_path: Option<String>,
    /// Filing blocker when empty.
    #[serde(default)]
    pub required: bool,
}

/// One table column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocxNarrativeColumn {
    /// Row key.
    pub key: String,
    /// Header text.
    pub header: String,
}

/// `DocxNarrativeTable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxNarrativeTable {
    /// Table heading.
    pub title: String,
    /// Context path of the rows.
    pub rows_path: String,
    /// Columns.
    #[serde(default)]
    pub columns: Vec<DocxNarrativeColumn>,
}

/// `DocxNarrativeSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxNarrativeSchema {
    /// 1.
    #[serde(default = "default_schema_version")]
    pub schema_version: u8,
    /// `DOCX`.
    #[serde(default = "default_mode")]
    pub mode: String,
    /// Document title.
    pub title: String,
    /// Optional subtitle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Narrative sections.
    #[serde(default)]
    pub sections: Vec<DocxNarrativeSection>,
    /// Tables.
    #[serde(default)]
    pub tables: Vec<DocxNarrativeTable>,
}

impl DocxNarrativeSchema {
    /// Validates `mode`/`title`/sections exactly like `parseDocxNarrativeSchema`.
    ///
    /// # Errors
    /// The TypeScript message (the route maps it to `REPORT_SCHEMA_INVALID_DOCX`).
    pub fn validate(&self) -> Result<(), String> {
        const SHAPE: &str =
            "A DOCX schema requires schemaVersion 1, mode DOCX, a title and sections";
        if self.schema_version != 1 || self.mode != "DOCX" || self.title.is_empty() {
            return Err(SHAPE.to_owned());
        }
        for section in &self.sections {
            if section.key.is_empty() || section.title.is_empty() {
                return Err("Every DOCX section requires key and title".to_owned());
            }
            if !(1..=3).contains(&section.heading_level) {
                return Err("Every DOCX section requires key and title".to_owned());
            }
        }
        for table in &self.tables {
            if table.title.is_empty() || table.rows_path.is_empty() {
                return Err("Every DOCX table requires title, rowsPath and columns".to_owned());
            }
            for column in &table.columns {
                if column.key.is_empty() || column.header.is_empty() {
                    return Err("Every DOCX table column requires key and header".to_owned());
                }
            }
        }
        Ok(())
    }
}

/// The resolved narrative context the route builds from the canonical report context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocxRenderContext {
    /// Section key → resolved text (`contextPath` or `narrative[key]`).
    pub sections: BTreeMap<String, String>,
    /// Rows path → table rows (column key → text).
    pub tables: BTreeMap<String, Vec<BTreeMap<String, String>>>,
}

/// `escapeXml` including the control-character strip of the DOCX writer.
#[must_use]
pub fn escape_docx_text(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&apos;"),
            '\u{0000}'..='\u{0008}' | '\u{000B}' | '\u{000C}' | '\u{000E}'..='\u{001F}' => {}
            other => output.push(other),
        }
    }
    output
}

fn paragraph(text: &str, style: Option<&str>) -> String {
    let style_xml = style.map_or_else(String::new, |style| {
        format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>")
    });
    format!(
        "<w:p>{style_xml}<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        escape_docx_text(text)
    )
}

fn table_cell(value: &str, bold: bool) -> String {
    let style = if bold {
        "<w:pPr><w:pStyle w:val=\"TableHeader\"/></w:pPr>"
    } else {
        ""
    };
    let run_properties = if bold { "<w:rPr><w:b/></w:rPr>" } else { "" };
    format!(
        "<w:tc><w:tcPr><w:tcW w:w=\"0\" w:type=\"auto\"/></w:tcPr><w:p>{style}<w:r>{run_properties}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>",
        escape_docx_text(value)
    )
}

fn table(title: &str, headers: &[String], rows: &[Vec<String>]) -> String {
    let header_cells: String = headers
        .iter()
        .map(|header| table_cell(header, true))
        .collect();
    let body: String = rows
        .iter()
        .map(|row| {
            let cells: String = row.iter().map(|value| table_cell(value, false)).collect();
            format!("<w:tr>{cells}</w:tr>")
        })
        .collect();
    format!(
        "{}<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tr>{header_cells}</w:tr>{body}</w:tbl>",
        paragraph(title, Some("Heading2"))
    )
}

fn document_xml(
    schema: &DocxNarrativeSchema,
    context: &DocxRenderContext,
    issues: &mut Vec<TemplateIssue>,
) -> String {
    let mut body: Vec<String> = vec![paragraph(&schema.title, Some("Title"))];
    if let Some(subtitle) = &schema.subtitle {
        body.push(paragraph(subtitle, Some("Subtitle")));
    }
    for section in &schema.sections {
        let value = context.sections.get(&section.key);
        let is_blank = value.is_none_or(|text| text.trim().is_empty());
        if section.required && is_blank {
            issues.push(TemplateIssue {
                path: format!("/narrative/{}", section.key),
                rule: "REQUIRED_SECTION".to_owned(),
                message: format!("Required section '{}' is missing", section.key),
                actual: None,
            });
            continue;
        }
        if is_blank {
            continue;
        }
        let style = match section.heading_level {
            3 => "Heading3",
            2 => "Heading2",
            _ => "Heading1",
        };
        body.push(paragraph(&section.title, Some(style)));
        let text = value.map_or("", String::as_str);
        for chunk in text
            .split("\n\n")
            .map(str::trim)
            .filter(|chunk| !chunk.is_empty())
        {
            body.push(paragraph(chunk, None));
        }
    }
    for spec in &schema.tables {
        let rows = context.tables.get(&spec.rows_path);
        let Some(rows) = rows.filter(|rows| !rows.is_empty()) else {
            continue;
        };
        let headers: Vec<String> = spec
            .columns
            .iter()
            .map(|column| column.header.clone())
            .collect();
        let body_rows: Vec<Vec<String>> = rows
            .iter()
            .map(|row| {
                spec.columns
                    .iter()
                    .map(|column| row.get(&column.key).cloned().unwrap_or_default())
                    .collect()
            })
            .collect();
        body.push(table(&spec.title, &headers, &body_rows));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\"/></w:sectPr></w:body></w:document>",
        body.join("")
    )
}

/// `stylesXml` verbatim.
pub const STYLES_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:b/><w:sz w:val=\"36\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Subtitle\"><w:name w:val=\"Subtitle\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"22\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:b/><w:sz w:val=\"28\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:b/><w:sz w:val=\"24\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading3\"><w:name w:val=\"heading 3\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:b/><w:sz w:val=\"22\"/></w:rPr></w:style><w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:tblPr><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:left w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:right w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/></w:tblBorders></w:tblPr></w:style></w:styles>";

/// `[Content_Types].xml` verbatim.
pub const CONTENT_TYPES_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>";
/// `_rels/.rels` verbatim.
pub const PACKAGE_RELS_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
/// `word/_rels/document.xml.rels` verbatim.
pub const DOCUMENT_RELS_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";

/// The XML parts of a rendered document (for canonical golden comparison).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocxParts {
    /// `[Content_Types].xml`.
    pub content_types: String,
    /// `_rels/.rels`.
    pub package_rels: String,
    /// `word/document.xml`.
    pub document: String,
    /// `word/styles.xml`.
    pub styles: String,
    /// `word/_rels/document.xml.rels`.
    pub document_rels: String,
}

/// `renderRegulatoryDocx`.
///
/// # Errors
/// [`OfficeError::DocxRender`] when the zip cannot be written (never for a narrative problem; a
/// missing required section becomes an issue).
pub fn render_regulatory_docx(
    schema: &DocxNarrativeSchema,
    context: &DocxRenderContext,
) -> Result<(Vec<u8>, Vec<TemplateIssue>), OfficeError> {
    let (buffer, issues, _parts) = render_regulatory_docx_parts(schema, context)?;
    Ok((buffer, issues))
}

/// Renders the document and returns its XML parts for canonical tests.
///
/// # Errors
/// [`OfficeError::DocxRender`] when the zip cannot be written.
pub fn render_regulatory_docx_parts(
    schema: &DocxNarrativeSchema,
    context: &DocxRenderContext,
) -> Result<(Vec<u8>, Vec<TemplateIssue>, DocxParts), OfficeError> {
    let mut issues = Vec::new();
    let document = document_xml(schema, context, &mut issues);
    let parts = DocxParts {
        content_types: CONTENT_TYPES_XML.to_owned(),
        package_rels: PACKAGE_RELS_XML.to_owned(),
        document,
        styles: STYLES_XML.to_owned(),
        document_rels: DOCUMENT_RELS_XML.to_owned(),
    };
    let buffer = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(buffer);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, content) in [
        ("[Content_Types].xml", &parts.content_types),
        ("_rels/.rels", &parts.package_rels),
        ("word/document.xml", &parts.document),
        ("word/styles.xml", &parts.styles),
        ("word/_rels/document.xml.rels", &parts.document_rels),
    ] {
        writer
            .start_file(name, options)
            .map_err(|error| OfficeError::DocxRender(error.to_string()))?;
        writer
            .write_all(content.as_bytes())
            .map_err(|error| OfficeError::DocxRender(error.to_string()))?;
    }
    let bytes = writer
        .finish()
        .map_err(|error| OfficeError::DocxRender(error.to_string()))?;
    Ok((bytes.into_inner(), issues, parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> DocxNarrativeSchema {
        DocxNarrativeSchema {
            schema_version: 1,
            mode: "DOCX".to_owned(),
            title: "Operational incident report".to_owned(),
            subtitle: Some("Provisional".to_owned()),
            sections: vec![
                DocxNarrativeSection {
                    key: "summary".to_owned(),
                    title: "Incident summary".to_owned(),
                    heading_level: 1,
                    context_path: None,
                    required: true,
                },
                DocxNarrativeSection {
                    key: "rootCause".to_owned(),
                    title: "Root cause".to_owned(),
                    heading_level: 2,
                    context_path: None,
                    required: false,
                },
                DocxNarrativeSection {
                    key: "remediation".to_owned(),
                    title: "Remediation".to_owned(),
                    heading_level: 1,
                    context_path: None,
                    required: true,
                },
            ],
            tables: vec![DocxNarrativeTable {
                title: "Timeline".to_owned(),
                rows_path: "timeline".to_owned(),
                columns: vec![
                    DocxNarrativeColumn {
                        key: "at".to_owned(),
                        header: "Time".to_owned(),
                    },
                    DocxNarrativeColumn {
                        key: "event".to_owned(),
                        header: "Event".to_owned(),
                    },
                ],
            }],
        }
    }

    #[test]
    fn the_schema_validator_matches_the_typescript_messages() {
        let mut broken = schema();
        broken.sections.push(DocxNarrativeSection {
            key: String::new(),
            title: "x".to_owned(),
            heading_level: 1,
            context_path: None,
            required: false,
        });
        assert_eq!(
            broken.validate().expect_err("section"),
            "Every DOCX section requires key and title"
        );
        let mut shape = schema();
        shape.mode = "XLSX".to_owned();
        assert_eq!(
            shape.validate().expect_err("shape"),
            "A DOCX schema requires schemaVersion 1, mode DOCX, a title and sections"
        );
        schema().validate().expect("valid");
    }

    #[test]
    fn required_sections_are_reported_and_the_body_is_escaped() {
        let mut context = DocxRenderContext::default();
        context
            .sections
            .insert("summary".to_owned(), "A <b> & c".to_owned());
        context
            .sections
            .insert("rootCause".to_owned(), "first\n\nsecond".to_owned());
        context.tables.insert(
            "timeline".to_owned(),
            vec![BTreeMap::from([
                ("at".to_owned(), "10:00".to_owned()),
                ("event".to_owned(), "detected".to_owned()),
            ])],
        );
        let (_, issues, parts) = render_regulatory_docx_parts(&schema(), &context).expect("render");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].path, "/narrative/remediation");
        assert!(parts.document.contains("A &lt;b&gt; &amp; c"));
        assert!(parts.document.contains(
            "<w:pStyle w:val=\"Heading2\"/></w:pPr><w:r><w:t xml:space=\"preserve\">Root cause"
        ));
        // Title + subtitle (2), summary heading + paragraph (2), root-cause heading + two
        // paragraphs (3), table heading (1) and four table cells (4) = 12, as in the TS renderer.
        assert_eq!(parts.document.matches("<w:p>").count(), 12);
        assert!(parts.document.contains("<w:tbl>"));
        assert!(parts.document.contains("detected"));
    }

    #[test]
    fn the_package_has_the_five_typescript_parts() {
        let (bytes, _, parts) =
            render_regulatory_docx_parts(&schema(), &DocxRenderContext::default()).expect("render");
        assert!(parts.document.starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document"
        ));
        assert_eq!(parts.styles, STYLES_XML);
        let reader = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(reader).expect("archive");
        let names: Vec<String> = (0..archive.len())
            .map(|index| {
                archive
                    .by_index(index)
                    .expect("entry")
                    .name()
                    .expect("name")
                    .into_owned()
            })
            .collect();
        assert_eq!(
            names,
            vec![
                "[Content_Types].xml",
                "_rels/.rels",
                "word/document.xml",
                "word/styles.xml",
                "word/_rels/document.xml.rels"
            ]
        );
    }
}
