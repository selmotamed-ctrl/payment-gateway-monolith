//! Office document structure for the regulatory reporting engine.
//!
//! Port of `core-back/lib/contentDisposition.ts`, `core-back/lib/docx/regulatoryDocx.ts` and
//! `core-back/lib/xlsx/regulatoryWorkbook.ts` (the data structures only, task P8-T03).
//!
//! - [`content_disposition`] produces the RFC 6266 header value (ASCII fallback plus
//!   `filename*=UTF-8''`) that keeps an Arabic file name from breaking the download.
//! - [`regulatory_filename`] is the fixed `report-<id>.xlsx|docx` name and
//!   [`X_CONTENT_SHA256`] the header that pins the approved bytes.
//! - [`DocxSpec`] and [`XlsxSheet`] are the narrative/workbook descriptions the compliance
//!   generator fills; `rust_xlsxwriter` renders an [`XlsxSheet`] list to the bytes Excel opens
//!   ([`render_workbook`]). The WordprocessingML writer remains a later step.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod disposition;
pub mod docx;
pub mod error;
pub mod names;
pub mod regulatory_docx;
pub mod regulatory_workbook;
pub mod template;
pub mod xlsx;

pub use disposition::{
    content_disposition, content_disposition_with, encode_rfc5987, DispositionKind, MAX_NAME_CHARS,
};
pub use docx::{DocxSection, DocxSpec, DocxTable, DOCX_MODE, DOCX_SCHEMA_VERSION};
pub use error::OfficeError;
pub use names::{
    regulatory_disposition, regulatory_filename, OfficeFormat, CONTENT_TYPE_DOCX,
    CONTENT_TYPE_XLSX, CONTENT_TYPE_XML, REGULATORY_FILENAME_PREFIX, X_CONTENT_SHA256,
};
pub use regulatory_docx::{
    render_regulatory_docx, render_regulatory_docx_parts, DocxNarrativeColumn, DocxNarrativeSchema,
    DocxNarrativeSection, DocxNarrativeTable, DocxParts, DocxRenderContext, DOCUMENT_RELS_XML,
    STYLES_XML,
};
pub use regulatory_workbook::{
    excel_serial, render_generated_workbook, render_regulatory_workbook, render_template_workbook,
    safe_text, template_binding_required, CellInput, ValidationValue, WorkbookColumn,
    WorkbookNarrativeSection, WorkbookRenderContext, WorkbookRows, WorkbookSchema, WorkbookSheet,
    WorkbookTotal, WorkbookValidation, XlsxTemplateBinding, XlsxTemplateColumnBinding,
    XlsxTemplateNarrativeBinding, XlsxTemplateSheetBinding, XlsxTemplateTotalBinding,
};
pub use template::{
    analyze_workbook_template, parse_xlsx_range, rewrite_zip,
    template_binding_required as xlsx_template_binding_required, ParsedRange, TemplateIssue,
    TemplateNamedRange, TemplateSecurity, TemplateSheetSummary, WorkbookTemplate,
    XlsxTemplateAnalysis, MAX_CELLS, MAX_COMPRESSED_BYTES, MAX_SHEETS, MAX_UNCOMPRESSED_BYTES,
};
pub use xlsx::{
    render_workbook, validate_workbook, TotalFunction, XlsxCell, XlsxCellKind, XlsxColumn,
    XlsxColumnType, XlsxRow, XlsxSheet, XlsxTotal, MAX_SHEET_NAME_CHARS, XLSX_SCHEMA_VERSION,
};
