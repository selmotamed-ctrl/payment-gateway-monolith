//! Content sniffing and executable rejection.
//!
//! Port of `core-back/lib/objectStorageSdk/sniff.ts` (magic numbers and the executable block).
//! SVG is sanitised elsewhere; this module only classifies.

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Pdf,
    Zip,
    Svg,
    Json,
    Text,
    Executable,
    Unknown,
}

impl DetectedKind {
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Svg => "image/svg+xml",
            Self::Json => "application/json",
            Self::Text => "text/plain",
            Self::Executable => "application/octet-stream",
            Self::Unknown => "application/octet-stream",
        }
    }
}

/// True when the bytes are a native executable or a script with a shebang.
#[must_use]
pub fn is_executable(data: &[u8]) -> bool {
    if data.len() >= 2 && data[0] == b'M' && data[1] == b'Z' {
        return true;
    }
    if data.starts_with(b"\x7fELF") {
        return true;
    }
    if data.len() >= 4 {
        let magic = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
        // Mach-O 32/64-bit, fat binaries.
        if matches!(
            magic,
            0xFEED_FACE | 0xFEED_FACF | 0xCEFA_EDFE | 0xCFFA_EDFE | 0xCAFE_BABE
        ) {
            return true;
        }
    }
    data.starts_with(b"#!")
}

/// Detect the content kind from magic bytes. Text/JSON/HTML are best-effort.
#[must_use]
pub fn detect_mime(data: &[u8]) -> DetectedKind {
    if data.len() >= 8 && data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return DetectedKind::Png;
    }
    if data.len() >= 3 && data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return DetectedKind::Jpeg;
    }
    if data.len() >= 6 && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
        return DetectedKind::Gif;
    }
    if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        return DetectedKind::Webp;
    }
    if data.starts_with(b"%PDF-") {
        return DetectedKind::Pdf;
    }
    if is_zip_container(data) {
        return DetectedKind::Zip;
    }
    if is_executable(data) {
        return DetectedKind::Executable;
    }
    let sample = &data[..data.len().min(2048)];
    let trimmed = sample
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .map(|index| &sample[index..])
        .unwrap_or(&[]);
    if trimmed.starts_with(b"<svg") || trimmed.starts_with(b"<?xml") && contains_svg(trimmed) {
        return DetectedKind::Svg;
    }
    if trimmed.starts_with(b"{") || trimmed.starts_with(b"[") {
        return DetectedKind::Json;
    }
    if !data.is_empty()
        && data.iter().all(|byte| {
            *byte == 0x09
                || *byte == 0x0A
                || *byte == 0x0D
                || (0x20..0x7F).contains(byte)
                || *byte >= 0x80
        })
    {
        return DetectedKind::Text;
    }
    DetectedKind::Unknown
}

/// Detect the MIME type with the full TS ladder
/// (`detectMimeTypeFromMagicBytes` in `core-back/lib/objectStorageSdk/sniff.ts`).
///
/// The enum form above cannot express gzip, fonts, XML or CSV without breaking every exhaustive
/// match, so this function carries the richer set a stage policy needs. `claimed_mime_type` and
/// `original_filename` are only used for the CSV heuristic, exactly like TS.
#[must_use]
pub fn detect_mime_type(
    data: &[u8],
    claimed_mime_type: Option<&str>,
    original_filename: Option<&str>,
) -> &'static str {
    if data.is_empty() {
        return "application/octet-stream";
    }
    let header = &data[..data.len().min(4096)];
    if header.starts_with(b"%PDF-") {
        return "application/pdf";
    }
    if header.len() >= 8 && header.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if header.len() >= 3 && header.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if header.len() >= 12 && header.starts_with(b"RIFF") && &header[8..12] == b"WEBP" {
        return "image/webp";
    }
    if header.len() >= 2 && header[0] == 0x1F && header[1] == 0x8B {
        return "application/gzip";
    }
    if is_zip_container(header) {
        return "application/zip";
    }
    if header.starts_with(b"wOF2") {
        return "font/woff2";
    }
    if header.starts_with(b"wOFF") {
        return "font/woff";
    }
    if header.starts_with(&[0x00, 0x01, 0x00, 0x00]) {
        return "font/ttf";
    }
    if is_native_binary(header) {
        return "application/octet-stream";
    }
    let sample_bytes = &header[..header.len().min(2048)];
    let sample = String::from_utf8_lossy(sample_bytes);
    let sample = sample.trim_start();
    if sample.starts_with("<svg") || (sample.starts_with("<?xml") && sample.contains("<svg")) {
        return "image/svg+xml";
    }
    if sample.starts_with("<?xml")
        || sample.starts_with("<Document")
        || sample.starts_with("<BkToCstmrStmt")
    {
        return "application/xml";
    }
    if sample.starts_with('{') || sample.starts_with('[') {
        return "application/json";
    }
    let binary = header.iter().take(512).any(|byte| *byte == 0);
    if !binary {
        let lower_name = original_filename.unwrap_or_default().to_ascii_lowercase();
        if claimed_mime_type == Some("text/csv")
            || lower_name.ends_with(".csv")
            || sample.contains(',')
        {
            return "text/csv";
        }
        return "text/plain";
    }
    "application/octet-stream"
}

/// `PK\x03\x04` (a normal member), `PK\x05\x06` (an empty archive) or `PK\x07\x08` (a spanned
/// archive); xlsx and docx are ZIP containers.
fn is_zip_container(data: &[u8]) -> bool {
    data.len() >= 4
        && data.starts_with(b"PK")
        && ((data[2] == 0x03 && data[3] == 0x04)
            || (data[2] == 0x05 && data[3] == 0x06)
            || (data[2] == 0x07 && data[3] == 0x08))
}

/// ELF, PE (`MZ`) and Mach-O/fat headers, the set the TS detector refuses.
fn is_native_binary(data: &[u8]) -> bool {
    data.starts_with(b"\x7fELF")
        || (data.len() >= 2 && data[0] == b'M' && data[1] == b'Z')
        || (data.len() >= 4
            && matches!(data[0], 0xFE | 0xCE | 0xCF | 0xCA)
            && matches!(data[1], 0xED | 0xFA))
}

fn contains_svg(data: &[u8]) -> bool {
    data.windows(4).any(|window| window == b"<svg")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_images_and_pdf() {
        assert_eq!(detect_mime(b"\x89PNG\r\n\x1a\nrest"), DetectedKind::Png);
        assert_eq!(detect_mime(b"%PDF-1.7"), DetectedKind::Pdf);
        assert_eq!(detect_mime(b"PK\x03\x04"), DetectedKind::Zip);
    }

    #[test]
    fn rejects_executables() {
        assert!(is_executable(b"MZ\x90\x00"));
        assert!(is_executable(b"\x7fELF"));
        assert!(is_executable(b"#!/bin/sh\n"));
        assert_eq!(detect_mime(b"MZ\x90\x00"), DetectedKind::Executable);
    }

    #[test]
    fn detects_svg_and_json() {
        assert_eq!(
            detect_mime(b"  <svg xmlns=\"...\"></svg>"),
            DetectedKind::Svg
        );
        assert_eq!(detect_mime(br#"{"a":1}"#), DetectedKind::Json);
    }

    #[test]
    fn the_mime_ladder_matches_the_typescript_order() {
        assert_eq!(
            detect_mime_type(b"%PDF-1.7", Some("image/png"), Some("x.png")),
            "application/pdf"
        );
        assert_eq!(
            detect_mime_type(b"\x1f\x8b\x08rest", None, None),
            "application/gzip"
        );
        assert_eq!(
            detect_mime_type(b"PK\x05\x06", None, None),
            "application/zip"
        );
        assert_eq!(
            detect_mime_type(b"PK\x07\x08", None, None),
            "application/zip"
        );
        assert_eq!(detect_mime_type(b"wOF2\x00rest", None, None), "font/woff2");
        assert_eq!(detect_mime_type(b"wOFFrest", None, None), "font/woff");
        assert_eq!(
            detect_mime_type(&[0x00, 0x01, 0x00, 0x00, 0x10], None, None),
            "font/ttf"
        );
        assert_eq!(
            detect_mime_type(b"<?xml version=\"1.0\"?><root/>", None, None),
            "application/xml"
        );
        assert_eq!(
            detect_mime_type(b"<BkToCstmrStmt><x/></BkToCstmrStmt>", None, None),
            "application/xml"
        );
        assert_eq!(
            detect_mime_type(b"<?xml version=\"1.0\"?><svg/>", None, None),
            "image/svg+xml"
        );
        assert_eq!(
            detect_mime_type(b"provider,reference\n", Some("text/csv"), Some("s.csv")),
            "text/csv"
        );
        assert_eq!(
            detect_mime_type(b"provider,reference\n", None, None),
            "text/csv",
            "the TS comma heuristic applies without a claimed type"
        );
        assert_eq!(detect_mime_type(b"hello world", None, None), "text/plain");
        assert_eq!(
            detect_mime_type(b"\x00\x01\x02", None, None),
            "application/octet-stream"
        );
        assert_eq!(
            detect_mime_type(b"MZ\x90\x00", None, None),
            "application/octet-stream",
            "a native binary is never text"
        );
        assert_eq!(
            detect_mime_type(b"", None, None),
            "application/octet-stream"
        );
    }

    #[test]
    fn every_zip_signature_is_recognised() {
        for signature in [
            b"PK\x03\x04".as_slice(),
            b"PK\x05\x06".as_slice(),
            b"PK\x07\x08".as_slice(),
        ] {
            assert_eq!(detect_mime(signature), DetectedKind::Zip);
            assert_eq!(detect_mime_type(signature, None, None), "application/zip");
        }
    }
}
