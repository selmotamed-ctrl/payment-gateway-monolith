//! Comparison assets, CSV parsing and data URLs.
//!
//! Ports:
//! - `parseCsvRows` and `splitCsvRecords` from
//!   `core-back/lib/reportEngineSdk/verifier/AssetBundleValidator.ts` (the executor feeds every
//!   `text/csv` comparison baseline through it);
//! - the `application/json`/`text/csv` selection of `executeReport` in
//!   `core-back/lib/reportEngineSdk/index.ts`;
//! - `placeholderAssetDataUrl` from
//!   `core-back/lib/reportEngineSdk/preview/MockReportBundleBuilder.ts`, including the tiny
//!   base64 encoder (the crate has no base64 dependency).
//!
//! CSV cells stay **strings**: the remediation plan (A07) requires that `"0012"` keeps its leading
//! zeros and is only coerced to a decimal at comparison time.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::runtime::BoxFuture;
use crate::sql::Row;

/// A stored asset buffer (`ReportAssetStoragePort.getAssetBuffer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAsset {
    /// The declared MIME type.
    pub mime_type: String,
    /// The raw bytes.
    pub bytes: Vec<u8>,
    /// The recorded SHA-256, when the caller has it.
    pub sha256: Option<String>,
}

impl StoredAsset {
    /// A stored asset.
    #[must_use]
    pub fn new(mime_type: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            mime_type: mime_type.into(),
            bytes,
            sha256: None,
        }
    }

    /// True when the asset is a comparison baseline the executor can parse.
    #[must_use]
    pub fn is_comparison_baseline(&self) -> bool {
        matches!(self.mime_type.as_str(), "application/json" | "text/csv")
    }
}

/// Asset-store failure (`ReportAssetStoragePort` throws).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetError {
    /// The failure message.
    pub message: String,
}

impl std::fmt::Display for AssetError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for AssetError {}

/// `ReportAssetStoragePort.getAssetBuffer`.
pub trait AssetStore: Send + Sync {
    /// Loads one file from a bundle. `None` means "not stored", like the TS `null`.
    fn get_asset_buffer<'a>(
        &'a self,
        bundle_id: &'a str,
        relative_path: &'a str,
    ) -> BoxFuture<'a, Result<Option<StoredAsset>, AssetError>>;
}

/// An asset store with nothing in it (the SDK default when the host passes no bundles).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAssets;

impl AssetStore for NoAssets {
    fn get_asset_buffer<'a>(
        &'a self,
        _bundle_id: &'a str,
        _relative_path: &'a str,
    ) -> BoxFuture<'a, Result<Option<StoredAsset>, AssetError>> {
        Box::pin(async { Ok(None) })
    }
}

/// A CSV record splitter failure (`CSV_UNTERMINATED_QUOTE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvError {
    /// `CSV_UNTERMINATED_QUOTE`.
    pub code: &'static str,
}

impl std::fmt::Display for CsvError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code)
    }
}

impl std::error::Error for CsvError {}

/// `splitCsvRecords`: RFC-4180-ish splitting with double-quote escaping and CRLF handling.
pub fn split_csv_records(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let characters: Vec<char> = text.chars().collect();
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut index = 0;
    while index < characters.len() {
        let character = characters.get(index).copied().unwrap_or('\0');
        if quoted {
            if character == '"' {
                if characters.get(index + 1) == Some(&'"') {
                    current.push('"');
                    index += 2;
                    continue;
                }
                quoted = false;
            } else {
                current.push(character);
            }
            index += 1;
            continue;
        }
        match character {
            '"' => quoted = true,
            ',' => {
                record.push(std::mem::take(&mut current));
            }
            '\n' | '\r' => {
                if character == '\r' && characters.get(index + 1) == Some(&'\n') {
                    index += 1;
                }
                record.push(std::mem::take(&mut current));
                records.push(std::mem::take(&mut record));
            }
            other => current.push(other),
        }
        index += 1;
    }
    if quoted {
        return Err(CsvError {
            code: "CSV_UNTERMINATED_QUOTE",
        });
    }
    if !current.is_empty() || !record.is_empty() {
        record.push(current);
        records.push(record);
    }
    Ok(records)
}

/// `parseCsvRows`: header-trimmed string rows. Duplicate headers keep the last column (JS object
/// assignment).
pub fn parse_csv_rows(text: &str) -> Result<Vec<BTreeMap<String, String>>, CsvError> {
    let without_bom = text.strip_prefix('\u{feff}').unwrap_or(text);
    let records: Vec<Vec<String>> = split_csv_records(without_bom)?
        .into_iter()
        .filter(|record| {
            !(record.len() == 1 && record.first().is_none_or(|cell| cell.trim().is_empty()))
        })
        .collect();
    let Some(headers_record) = records.first() else {
        return Ok(Vec::new());
    };
    let headers: Vec<String> = headers_record
        .iter()
        .map(|header| header.trim().to_owned())
        .collect();
    let mut rows = Vec::with_capacity(records.len().saturating_sub(1));
    for cells in records.iter().skip(1) {
        let mut row = BTreeMap::new();
        for (index, header) in headers.iter().enumerate() {
            row.insert(
                header.clone(),
                cells.get(index).cloned().unwrap_or_default(),
            );
        }
        rows.push(row);
    }
    Ok(rows)
}

/// A string-keyed CSV row as a JSON row (values stay strings).
#[must_use]
pub fn string_row_to_row(row: &BTreeMap<String, String>) -> Row {
    let mut out = Row::new();
    for (key, value) in row {
        out.insert(key.clone(), Value::String(value.clone()));
    }
    out
}

/// `executeReport`'s comparison-asset parsing: JSON arrays of objects and CSV files.
///
/// Invalid JSON is ignored (verification rejects it first); a CSV error is returned so the caller
/// can surface it.
pub fn parse_comparison_assets(
    assets: &BTreeMap<String, StoredAsset>,
) -> Result<BTreeMap<String, Vec<Row>>, CsvError> {
    let mut comparison: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for (asset_key, asset) in assets {
        match asset.mime_type.as_str() {
            "application/json" => {
                let parsed: Option<Value> = serde_json::from_slice(&asset.bytes).ok();
                if let Some(Value::Array(items)) = parsed {
                    let rows: Vec<Row> = items
                        .into_iter()
                        .filter_map(|item| match item {
                            Value::Object(object) => Some(object),
                            _ => None,
                        })
                        .collect();
                    comparison.insert(asset_key.clone(), rows);
                }
            }
            "text/csv" => {
                let text = String::from_utf8_lossy(&asset.bytes);
                let rows = parse_csv_rows(&text)?;
                comparison.insert(
                    asset_key.clone(),
                    rows.iter().map(string_row_to_row).collect(),
                );
            }
            _ => {}
        }
    }
    Ok(comparison)
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding (`Buffer.toString("base64")`).
#[must_use]
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk.first().copied().unwrap_or(0);
        let second = chunk.get(1).copied();
        let third = chunk.get(2).copied();
        let triple = (u32::from(first) << 16)
            | (u32::from(second.unwrap_or(0)) << 8)
            | u32::from(third.unwrap_or(0));
        let indexes = [
            (triple >> 18) & 0x3f,
            (triple >> 12) & 0x3f,
            (triple >> 6) & 0x3f,
            triple & 0x3f,
        ];
        for (position, index) in indexes.iter().enumerate() {
            if position > chunk.len() {
                encoded.push('=');
            } else {
                let byte = BASE64_ALPHABET
                    .get(usize::try_from(*index).unwrap_or(0))
                    .copied()
                    .unwrap_or(b'A');
                encoded.push(char::from(byte));
            }
        }
    }
    encoded
}

/// `data:<mime>;base64,<payload>`.
#[must_use]
pub fn data_url(mime_type: &str, bytes: &[u8]) -> String {
    format!("data:{mime_type};base64,{}", encode_base64(bytes))
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// `placeholderAssetDataUrl`: a deterministic dashed SVG for the Studio mock preview.
#[must_use]
pub fn placeholder_asset_data_url(asset_key: &str, file_name: &str) -> String {
    const PALETTE: [&str; 5] = ["#0F766E", "#2563EB", "#7C3AED", "#DB2777", "#EA580C"];
    let color = PALETTE
        .get(asset_key.len() % PALETTE.len())
        .copied()
        .unwrap_or("#0F766E");
    let key = escape_xml(asset_key);
    let name = escape_xml(file_name);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"240\" viewBox=\"0 0 640 240\" role=\"img\" aria-label=\"{key}\"><rect width=\"640\" height=\"240\" fill=\"{color}\" opacity=\"0.12\"/><rect x=\"16\" y=\"16\" width=\"608\" height=\"208\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" stroke-dasharray=\"8 6\"/><text x=\"320\" y=\"112\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"28\" font-weight=\"700\" fill=\"{color}\">{key}</text><text x=\"320\" y=\"150\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"16\" fill=\"{color}\">{name}</text></svg>"
    );
    data_url("image/svg+xml", svg.as_bytes())
}

/// The `required_assets` entries the executor must load as comparison baselines.
#[must_use]
pub fn comparison_baseline_assets(
    spec: &crate::spec::ReportSpec,
) -> Vec<crate::spec::RequiredAsset> {
    spec.required_assets()
        .into_iter()
        .filter(|asset| asset.purpose.as_deref() == Some("COMPARISON_BASELINE_DATA"))
        .collect()
}

/// Merges the caller's asset buffers with the required comparison baselines loaded from a bundle.
///
/// `executeReport` loads a `COMPARISON_BASELINE_DATA` file when the caller passed the bundle id but
/// not the buffer (remediation A04); an asset already supplied always wins.
pub async fn resolve_comparison_assets(
    spec: &crate::spec::ReportSpec,
    provided: &BTreeMap<String, StoredAsset>,
    bundle_id: Option<&str>,
    store: &dyn AssetStore,
) -> Result<BTreeMap<String, StoredAsset>, AssetError> {
    let mut resolved = provided.clone();
    let Some(bundle_id) = bundle_id else {
        return Ok(resolved);
    };
    for required in comparison_baseline_assets(spec) {
        if resolved.contains_key(&required.asset_key) {
            continue;
        }
        let Some(file_name) = required.file_name.as_deref() else {
            continue;
        };
        if let Some(asset) = store.get_asset_buffer(bundle_id, file_name).await? {
            resolved.insert(required.asset_key.clone(), asset);
        }
    }
    Ok(resolved)
}

/// Builds `assetDataUrls` for the report's own required assets (chrome assets are added by the
/// caller once chrome is resolved).
pub async fn report_asset_data_urls(
    spec: &crate::spec::ReportSpec,
    provided: &BTreeMap<String, StoredAsset>,
    bundle_id: Option<&str>,
    store: &dyn AssetStore,
) -> Result<BTreeMap<String, String>, AssetError> {
    let mut urls = BTreeMap::new();
    for required in spec.required_assets() {
        let mut asset = provided.get(&required.asset_key).cloned();
        if asset.is_none() {
            if let (Some(bundle_id), Some(file_name)) = (bundle_id, required.file_name.as_deref()) {
                asset = store.get_asset_buffer(bundle_id, file_name).await?;
            }
        }
        if let Some(asset) = asset {
            urls.insert(
                required.asset_key.clone(),
                data_url(&asset.mime_type, &asset.bytes),
            );
        }
    }
    Ok(urls)
}

/// `mimeForFileName` (`assetStorage.ts`): the declared MIME type of a report asset.
#[must_use]
pub fn connector_mime(file_name: &str) -> &'static str {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".ttf") {
        "font/ttf"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".woff") {
        "font/woff"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".csv") {
        "text/csv"
    } else {
        "application/octet-stream"
    }
}

/// True when the bytes look like an SVG document (first 512 bytes contain `<svg`).
#[must_use]
pub fn is_svg(bytes: &[u8]) -> bool {
    String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).contains("<svg")
}

/// An empty JSON object row (helper for callers building synthetic rows).
#[must_use]
pub fn empty_row() -> Row {
    Map::new()
}

/// HMAC-SHA256 using RFC 2104 over `sha2::Sha256` (`E-F14` signed report asset URLs).
fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        k_block[..32].copy_from_slice(&digest);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut i_pad = [0x36u8; 64];
    let mut o_pad = [0x5cu8; 64];
    for idx in 0..64 {
        i_pad[idx] ^= k_block[idx];
        o_pad[idx] ^= k_block[idx];
    }
    let mut inner = Sha256::new();
    inner.update(i_pad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_pad);
    outer.update(inner_digest);
    let out = outer.finalize();
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&out);
    bytes
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn ct_eq_str(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Mint a short-lived HMAC-signed asset URL for report exports/scheduled deliveries (`E-F14`).
#[must_use]
pub fn sign_report_asset_url(
    base_url: &str,
    bundle_id: &str,
    asset_key: &str,
    expires_at_unix: i64,
    signing_key: &[u8],
) -> String {
    let canonical = format!("{bundle_id}:{asset_key}:{expires_at_unix}");
    let sig = hex_lower(&hmac_sha256(signing_key, canonical.as_bytes()));
    let trimmed = base_url.trim_end_matches('/');
    format!("{trimmed}/bundles/{bundle_id}/assets/{asset_key}?expires={expires_at_unix}&sig={sig}")
}

/// Verify an HMAC-signed asset URL with expiry and constant-time digest check (`E-F14`).
#[must_use]
pub fn verify_report_asset_signature(
    bundle_id: &str,
    asset_key: &str,
    expires_at_unix: i64,
    signature_hex: &str,
    now_unix: i64,
    signing_key: &[u8],
) -> bool {
    if expires_at_unix < now_unix {
        return false;
    }
    let canonical = format!("{bundle_id}:{asset_key}:{expires_at_unix}");
    let expected = hex_lower(&hmac_sha256(signing_key, canonical.as_bytes()));
    ct_eq_str(&expected, &signature_hex.to_ascii_lowercase())
}

/// Metadata payload for scheduled merchant report deliveries backed by signed URLs (`E-F14`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledReportDeliveryPayload {
    pub schedule_id: String,
    pub report_id: String,
    pub merchant_id: Option<String>,
    pub bundle_id: String,
    pub mime_type: String,
    pub sha256: String,
    pub signed_url: String,
    pub expires_at_unix: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn csv_parsing_matches_parse_csv_rows() {
        let rows = parse_csv_rows("code,amount\n0012,1\nAB,\"x,y\"\n").expect("csv");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("code").map(String::as_str), Some("0012"));
        assert_eq!(rows[1].get("amount").map(String::as_str), Some("x,y"));

        // BOM, CRLF, blank trailing record and a quoted newline.
        let rows = parse_csv_rows("\u{feff}a,b\r\n1,\"line\nbreak\"\r\n\r\n").expect("csv");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("b").map(String::as_str), Some("line\nbreak"));

        // A single empty record yields no rows, and an empty file yields none.
        assert!(parse_csv_rows("\n").expect("csv").is_empty());
        assert!(parse_csv_rows("").expect("csv").is_empty());
        // A quoted doubled quote.
        let rows = parse_csv_rows("a\n\"say \"\"hi\"\"\"\n").expect("csv");
        assert_eq!(rows[0].get("a").map(String::as_str), Some("say \"hi\""));
        // Unterminated quote.
        assert_eq!(
            parse_csv_rows("a\n\"unterminated"),
            Err(CsvError {
                code: "CSV_UNTERMINATED_QUOTE"
            })
        );
        // Duplicate headers keep the last value.
        let rows = parse_csv_rows("a,a\n1,2\n").expect("csv");
        assert_eq!(rows[0].get("a").map(String::as_str), Some("2"));
        // A short record pads with empty strings.
        let rows = parse_csv_rows("a,b\n1\n").expect("csv");
        assert_eq!(rows[0].get("b").map(String::as_str), Some(""));
    }

    #[test]
    fn comparison_assets_parse_json_and_csv() {
        let mut assets = BTreeMap::new();
        assets.insert(
            "json".to_owned(),
            StoredAsset::new(
                "application/json",
                br#"[{"code":"LYD","total":1000},{"skip":1}]"#.to_vec(),
            ),
        );
        assets.insert(
            "csv".to_owned(),
            StoredAsset::new("text/csv", b"code,total\nUSD,50\n".to_vec()),
        );
        assets.insert(
            "image".to_owned(),
            StoredAsset::new("image/png", vec![0x89, 0x50, 0x4e, 0x47]),
        );
        let parsed = parse_comparison_assets(&assets).expect("assets");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed["json"][0].get("total"), Some(&json!(1000)));
        assert_eq!(parsed["csv"][0].get("total"), Some(&json!("50")));
        assert!(!parsed.contains_key("image"));

        assets.insert(
            "broken".to_owned(),
            StoredAsset::new("application/json", b"not json".to_vec()),
        );
        assert!(parse_comparison_assets(&assets).expect("assets").len() == 2);
        let mut csv_error = BTreeMap::new();
        csv_error.insert(
            "csv".to_owned(),
            StoredAsset::new("text/csv", b"a\n\"oops".to_vec()),
        );
        assert!(parse_comparison_assets(&csv_error).is_err());
    }

    #[test]
    fn base64_matches_the_node_encoder() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(
            data_url("text/plain", b"foo"),
            "data:text/plain;base64,Zm9v"
        );
    }

    #[test]
    fn placeholder_assets_are_deterministic_svg_data_urls() {
        let url = placeholder_asset_data_url("logo", "logo.png");
        assert!(url.starts_with("data:image/svg+xml;base64,"));
        let url = placeholder_asset_data_url("a&b", "<file>");
        assert!(url.starts_with("data:image/svg+xml;base64,"));
        assert_eq!(
            placeholder_asset_data_url("logo", "logo.png"),
            placeholder_asset_data_url("logo", "logo.png")
        );
        assert_eq!(escape_xml("<a&b>"), "&lt;a&amp;b&gt;");
    }

    #[test]
    fn comparison_baselines_are_selected_by_purpose() {
        let spec: crate::spec::ReportSpec = serde_json::from_value(json!({
            "required_assets": [
                {"asset_key": "baseline", "file_name": "baseline.json", "mime_type": "application/json", "purpose": "COMPARISON_BASELINE_DATA"},
                {"asset_key": "logo", "file_name": "logo.png", "mime_type": "image/png", "purpose": "VISUAL_IMAGE"}
            ]
        }))
        .expect("spec");
        let baselines = comparison_baseline_assets(&spec);
        assert_eq!(baselines.len(), 1);
        assert_eq!(baselines[0].asset_key, "baseline");
    }

    #[test]
    fn async_asset_resolution_loads_only_missing_baselines() {
        struct Store {
            calls: std::sync::Mutex<Vec<String>>,
        }
        impl AssetStore for Store {
            fn get_asset_buffer<'a>(
                &'a self,
                bundle_id: &'a str,
                relative_path: &'a str,
            ) -> BoxFuture<'a, Result<Option<StoredAsset>, AssetError>> {
                Box::pin(async move {
                    self.calls
                        .lock()
                        .map(|mut calls| calls.push(format!("{bundle_id}/{relative_path}")))
                        .ok();
                    Ok(Some(StoredAsset::new(
                        "application/json",
                        b"[{\"code\":\"LYD\"}]".to_vec(),
                    )))
                })
            }
        }
        let spec: crate::spec::ReportSpec = serde_json::from_value(json!({
            "required_assets": [
                {"asset_key": "baseline", "file_name": "baseline.json", "mime_type": "application/json", "purpose": "COMPARISON_BASELINE_DATA"}
            ]
        }))
        .expect("spec");
        let store = Store {
            calls: std::sync::Mutex::new(Vec::new()),
        };
        let mut provided = BTreeMap::new();
        provided.insert(
            "baseline".to_owned(),
            StoredAsset::new("application/json", b"[]".to_vec()),
        );
        let resolved = block_on(resolve_comparison_assets(
            &spec,
            &provided,
            Some("bundle-1"),
            &store,
        ))
        .expect("resolves");
        assert_eq!(resolved.len(), 1, "a supplied buffer wins");
        assert!(store
            .calls
            .lock()
            .map(|calls| calls.is_empty())
            .unwrap_or(false));

        // Without the buffer the store is asked for the canonical file name.
        let resolved = block_on(resolve_comparison_assets(
            &spec,
            &BTreeMap::new(),
            Some("bundle-1"),
            &store,
        ))
        .expect("resolves");
        assert_eq!(resolved.len(), 1);
        assert_eq!(
            store
                .calls
                .lock()
                .map(|calls| calls.clone())
                .unwrap_or_default(),
            vec!["bundle-1/baseline.json".to_owned()]
        );
        let urls = block_on(report_asset_data_urls(
            &spec,
            &BTreeMap::new(),
            Some("bundle-1"),
            &store,
        ))
        .expect("urls");
        assert!(urls["baseline"].starts_with("data:application/json;base64,"));
    }

    #[test]
    fn signed_report_asset_urls_verify_and_expire() {
        let url = sign_report_asset_url(
            "https://reports.example.ly",
            "bnd_01",
            "statement.xlsx",
            1_800_000_000,
            b"super-secret-signing-key",
        );
        assert!(url.contains("/bundles/bnd_01/assets/statement.xlsx?expires=1800000000&sig="));
        let sig = url.split("&sig=").nth(1).expect("sig param");
        assert!(verify_report_asset_signature(
            "bnd_01",
            "statement.xlsx",
            1_800_000_000,
            sig,
            1_799_999_999,
            b"super-secret-signing-key",
        ));
        assert!(!verify_report_asset_signature(
            "bnd_01",
            "other.xlsx",
            1_800_000_000,
            sig,
            1_799_999_999,
            b"super-secret-signing-key",
        ));
        assert!(!verify_report_asset_signature(
            "bnd_01",
            "statement.xlsx",
            1_800_000_000,
            sig,
            1_800_000_001,
            b"super-secret-signing-key",
        ));
    }

    /// A tiny executor for the crate's own futures (no runtime dependency, no unsafe).
    ///
    /// The asset-store futures the tests use are ready on the first poll; a pending future is
    /// retried after a 1 ms sleep instead of being woken.
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};

        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }
}
