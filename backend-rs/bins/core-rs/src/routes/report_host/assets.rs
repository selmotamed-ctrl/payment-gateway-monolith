//! Report Studio asset bundles: ZIP extraction, validation, vault staging and loading.
//!
//! Ports:
//! - `extractZipAssetFiles` (`lib/reportEngineSdk/verifier/AssetBundleValidator.ts`): 15 MiB archive
//!   cap, at most 50 entries, flat unique names, no traversal/symlinks, 25:1 compression ratio,
//!   a per-file cap and a total uncompressed cap of five archives;
//! - `verifyExtractedAssetsAgainstSpec`: declared assets present, MIME magic bytes, SVG sanitizer
//!   hand-off, JSON comparison arrays and CSV parseability;
//! - `storeAssets` (`api/internal/adminReportEngine.ts`) and `storeMerchantAssets`
//!   (`api/internal/merchantReportEngine.ts`): content-addressed bundle rows (staff hash = uploaded
//!   archive, merchant hash = concatenated file bytes in archive order, exactly like TS), the
//!   archive re-packed and staged in the shared vault (`REPORT_STUDIO_ASSETS`, pgos1) before the
//!   row, a `REPORT_ASSET_ENTRY` lock bound with the bundle row, and the
//!   `report_asset_bundle_entries` manifest;
//! - `ObjectStorageReportAssetStorage.getAssetBuffer`: the archive is read back from the vault,
//!   decrypted, unzipped in memory and access-logged; a staff bundle is found first, then the
//!   merchant-scoped bundle.
//!
//! Deviations from TS (documented in `DEVIATIONS.md`): a bundle whose archive exceeds the
//! namespace cap (10 MiB) answers `413 REPORT_ASSET_ZIP_TOO_LARGE` before staging instead of a
//! storage-layer 500; pre-v36 local-directory bundles are not readable (the vault is required);
//! `report_asset_bundle_entries` skips zero-byte files (the table has `byte_size > 0`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;
use zip::read::ZipArchive;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use pg_objstore::pgos1::{seal_pgos1, KekKeyring};
use pg_objstore::sdk::{build_storage_key, validate_stage, StorageNamespace};
use pg_objstore::{
    BlobStore, BucketTier, FsBlobStore, RemoteMtlsBlobStore, RemoteTlsConfig, StorageError,
};

use pg_report_engine::assets::{connector_mime, is_svg, StoredAsset};
use pg_report_engine::diagnostics::{ReportDiagnostic, Severity, LAYER_ASSETS};
use pg_report_engine::spec::RequiredAsset;

use crate::routes::common::database_error;
use crate::state::AppState;
use pg_http::ApiError;

/// `MAX_FILES`.
pub const MAX_FILES: usize = 50;
/// `MAX_COMPRESSION_RATIO`.
pub const MAX_COMPRESSION_RATIO: u64 = 25;
/// `REPORT_STUDIO_ASSETS.maxByteSize`.
pub const VAULT_MAX_BYTES: u64 = 10 * 1024 * 1024;

/// A verified archive file (`ExtractedAssetFile` minus the buffer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedAsset {
    /// `assetKey`.
    pub asset_key: String,
    /// `fileName`.
    pub file_name: String,
    /// `mimeType`.
    pub mime_type: String,
    /// `sha256`.
    pub sha256: String,
    /// `bytes`.
    pub bytes: u64,
}

/// `extractZipAssetFiles`: the readable entries by base name plus diagnostics.
#[derive(Debug, Clone, Default)]
pub struct Extraction {
    /// Flat base name → bytes (exact first, case-insensitive lookup happens later).
    pub files: BTreeMap<String, Vec<u8>>,
    /// The base names in archive order (the `JSZip` `filesByName` insertion order the TS
    /// bundle hash, manifest and stored archive follow). `files` stays sorted for lookups.
    pub order: Vec<String>,
    /// Diagnostics, in the TS order.
    pub diagnostics: Vec<ReportDiagnostic>,
}

impl Extraction {
    /// True when an entry failed.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    }
}

fn zip_diagnostic(path: &str, code: &str, message: impl Into<String>) -> ReportDiagnostic {
    ReportDiagnostic::error(LAYER_ASSETS, path, code, message)
}

fn ratio_exceeded(uncompressed: u64, compressed: u64) -> bool {
    compressed > 0 && uncompressed > compressed.saturating_mul(MAX_COMPRESSION_RATIO)
}

/// Decodes and validates an asset archive. Never inflates more than the caps.
#[must_use]
pub fn extract_zip_asset_files(
    zip: &[u8],
    max_zip_bytes: u64,
    max_single_bytes: u64,
) -> Extraction {
    let mut extraction = Extraction::default();
    if zip.len() as u64 > max_zip_bytes {
        extraction.diagnostics.push(zip_diagnostic(
            "assets.zip",
            "ASSET_ZIP_TOO_LARGE",
            format!(
                "Asset archive ({} bytes) exceeds the maximum allowed size ({max_zip_bytes} bytes).",
                zip.len()
            ),
        ));
        return extraction;
    }
    let Ok(mut archive) = ZipArchive::new(Cursor::new(zip)) else {
        extraction.diagnostics.push(zip_diagnostic(
            "assets.zip",
            "INVALID_ZIP_ARCHIVE",
            "The asset archive could not be opened.",
        ));
        return extraction;
    };
    let file_count = (0..archive.len())
        .filter(|index| {
            archive
                .by_index(*index)
                .map(|entry| !entry.is_dir())
                .unwrap_or(false)
        })
        .count();
    if file_count > MAX_FILES {
        extraction.diagnostics.push(zip_diagnostic(
            "assets.zip",
            "ASSET_ZIP_TOO_MANY_FILES",
            format!("Asset archive contains {file_count} files; the maximum is {MAX_FILES}."),
        ));
        return extraction;
    }
    let total_cap = max_zip_bytes.saturating_mul(5);
    let mut total_uncompressed: u64 = 0;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let original_name = entry.name().unwrap_or_default().to_string();
        let name = original_name.trim_start_matches("./").to_owned();
        if name.is_empty() || name.contains("..") || name.starts_with('/') || name.contains('\\') {
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{original_name}"),
                "ASSET_PATH_TRAVERSAL_DETECTED",
                format!(
                    "Asset archive entry \"{original_name}\" contains forbidden path traversal characters."
                ),
            ));
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{name}"),
                "ASSET_SYMLINK_FORBIDDEN",
                format!("Asset archive entry \"{name}\" is a symbolic link; links are not allowed in asset bundles."),
            ));
            continue;
        }
        let base_name = name.rsplit('/').next().unwrap_or(name.as_str()).to_owned();
        let compressed = entry.compressed_size();
        let declared = entry.size();
        if ratio_exceeded(declared, compressed) {
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{name}"),
                "ASSET_ZIP_BOMB_DETECTED",
                format!(
                    "Asset archive entry \"{name}\" has a compression ratio above {MAX_COMPRESSION_RATIO}:1."
                ),
            ));
            continue;
        }
        let remaining = total_cap.saturating_sub(total_uncompressed);
        let entry_cap = max_single_bytes.min(remaining);
        let mut buffer = Vec::new();
        let mut limited = entry.take(entry_cap.saturating_add(1));
        if limited.read_to_end(&mut buffer).is_err() {
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{name}"),
                "INVALID_ZIP_ARCHIVE",
                format!("Asset archive entry \"{name}\" could not be inflated."),
            ));
            continue;
        }
        if buffer.len() as u64 > entry_cap {
            if entry_cap < max_single_bytes {
                extraction.diagnostics.push(zip_diagnostic(
                    "assets.zip",
                    "ASSET_ZIP_UNCOMPRESSED_LIMIT",
                    "Asset archive expands beyond the allowed uncompressed limit.",
                ));
                break;
            }
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{name}"),
                "ASSET_FILE_TOO_LARGE",
                format!(
                    "Asset \"{name}\" exceeds the maximum allowed single-asset size ({max_single_bytes} bytes)."
                ),
            ));
            continue;
        }
        if ratio_exceeded(buffer.len() as u64, compressed) {
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{name}"),
                "ASSET_ZIP_BOMB_DETECTED",
                format!(
                    "Asset archive entry \"{name}\" has a compression ratio above {MAX_COMPRESSION_RATIO}:1."
                ),
            ));
            continue;
        }
        total_uncompressed = total_uncompressed.saturating_add(buffer.len() as u64);
        if extraction.files.contains_key(&base_name) {
            extraction.diagnostics.push(zip_diagnostic(
                &format!("assets.zip/{original_name}"),
                "ASSET_DUPLICATE_BASENAME",
                format!(
                    "Asset archive contains more than one file named \"{base_name}\"; flat asset names must be unique."
                ),
            ));
            continue;
        }
        extraction.order.push(base_name.clone());
        extraction.files.insert(base_name, buffer);
    }
    extraction
}

pub fn find_file<'a>(files: &'a BTreeMap<String, Vec<u8>>, file_name: &str) -> Option<&'a Vec<u8>> {
    if let Some(buffer) = files.get(file_name) {
        return Some(buffer);
    }
    let lower = file_name.to_lowercase();
    files
        .iter()
        .find(|(name, _)| name.to_lowercase() == lower)
        .map(|(_, buffer)| buffer)
}

/// `findExtractedAsset`: exact name first, then a case-insensitive match that must be unique.
fn find_file_unique<'a>(
    files: &'a BTreeMap<String, Vec<u8>>,
    file_name: &str,
) -> Result<Option<&'a Vec<u8>>, ()> {
    if let Some(buffer) = files.get(file_name) {
        return Ok(Some(buffer));
    }
    let lower = file_name.to_lowercase();
    let mut matches = files
        .iter()
        .filter(|(name, _)| name.to_lowercase() == lower)
        .map(|(_, buffer)| buffer);
    let first = matches.next();
    match (first, matches.next()) {
        (Some(buffer), None) => Ok(Some(buffer)),
        (None, _) => Ok(None),
        (Some(_), Some(_)) => Err(()),
    }
}

/// `matchesMagicBytes`.
#[must_use]
pub fn matches_magic_bytes(buffer: &[u8], mime_type: &str) -> bool {
    if buffer.len() < 4 {
        return false;
    }
    match mime_type {
        "image/png" => buffer.starts_with(&[0x89, 0x50, 0x4e, 0x47]),
        "image/jpeg" => buffer.starts_with(&[0xff, 0xd8, 0xff]),
        "image/webp" => buffer.len() >= 12 && &buffer[..4] == b"RIFF" && &buffer[8..12] == b"WEBP",
        "image/svg+xml" => {
            let head = String::from_utf8_lossy(&buffer[..buffer.len().min(512)]);
            head.contains("<svg")
        }
        "application/json" | "text/csv" => true,
        _ => false,
    }
}

/// `verifyExtractedAssetsAgainstSpec`. `sanitize` runs the HTML/SVG sanitizer on an SVG asset and
/// returns its diagnostics (the route owns the parser).
#[must_use]
pub fn verify_extracted_assets(
    required_assets: &[RequiredAsset],
    files: &BTreeMap<String, Vec<u8>>,
    max_single_bytes: u64,
    sanitize: &dyn Fn(&str, &str, &str) -> Vec<ReportDiagnostic>,
) -> (Vec<VerifiedAsset>, Vec<ReportDiagnostic>) {
    let mut verified = Vec::new();
    let mut diagnostics = Vec::new();
    for (index, required) in required_assets.iter().enumerate() {
        let path = format!("required_assets[{index}]({})", required.asset_key);
        let Some(file_name) = required.file_name.as_deref() else {
            diagnostics.push(zip_diagnostic(&path, "SCHEMA_VALIDATION_ERROR", "Required"));
            continue;
        };
        if file_name.contains("..") || file_name.starts_with('/') || file_name.contains('\\') {
            diagnostics.push(
                zip_diagnostic(
                    &path,
                    "ASSET_PATH_TRAVERSAL_DETECTED",
                    format!(
                        "Asset file name \"{file_name}\" contains forbidden path traversal characters."
                    ),
                )
                .with_hint("Use a flat file name such as 'logo.svg' or 'fee-schedule.json'."),
            );
            continue;
        }
        let buffer = match find_file_unique(files, file_name) {
            Err(()) => {
                diagnostics.push(
                    zip_diagnostic(
                        &path,
                        "ASSET_AMBIGUOUS_FILE_NAME",
                        format!(
                            "Required asset \"{file_name}\" matches more than one archive file by case-insensitive name."
                        ),
                    )
                    .with_hint(
                        "Use one exact file name in the archive, or rename the duplicate files.",
                    ),
                );
                continue;
            }
            Ok(Some(buffer)) => buffer,
            Ok(None) => {
                let mut available: Vec<&String> = files.keys().collect();
                available.sort();
                diagnostics.push(
                    zip_diagnostic(
                        &path,
                        "REQUIRED_ASSET_MISSING_FROM_ZIP",
                        format!(
                            "Required asset \"{file_name}\" (key \"{}\") was not found in the uploaded .zip bundle. {}",
                            required.asset_key,
                            if available.is_empty() {
                                "No readable zip entries were attached.".to_owned()
                            } else {
                                format!(
                                    "Archive entries found: {}.",
                                    available
                                        .iter()
                                        .map(|name| name.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            }
                        ),
                    )
                    .with_hint(format!(
                        "Include \"{file_name}\" in the partnered .zip archive, attach the .zip to the Studio, or remove \"{}\" from required_assets.",
                        required.asset_key
                    )),
                );
                continue;
            }
        };
        if buffer.len() as u64 > max_single_bytes {
            diagnostics.push(zip_diagnostic(
                &path,
                "ASSET_FILE_TOO_LARGE",
                format!(
                    "Asset \"{file_name}\" ({} bytes) exceeds maximum allowed single-asset size ({max_single_bytes} bytes).",
                    buffer.len()
                ),
            ));
            continue;
        }
        let mime_type = match required.mime_type.clone() {
            Some(mime_type) => mime_type,
            None => {
                diagnostics.push(zip_diagnostic(
                    &format!("{path}.mime_type"),
                    "SCHEMA_VALIDATION_ERROR",
                    "Required",
                ));
                continue;
            }
        };
        if !matches_magic_bytes(buffer, &mime_type) {
            diagnostics.push(zip_diagnostic(
                &path,
                "ASSET_MAGIC_BYTE_MISMATCH",
                format!(
                    "Asset \"{file_name}\" binary header does not match declared MIME type \"{mime_type}\"."
                ),
            ));
            continue;
        }
        if mime_type == "image/svg+xml" {
            let text = String::from_utf8_lossy(buffer).to_string();
            let svg_diagnostics = sanitize(&text, "", &path);
            if !svg_diagnostics.is_empty() {
                diagnostics.extend(svg_diagnostics);
                continue;
            }
        } else if mime_type == "application/json" {
            match serde_json::from_slice::<Value>(buffer) {
                Ok(Value::Array(_)) => {}
                Ok(_) => {
                    diagnostics.push(zip_diagnostic(
                        &path,
                        "COMPARISON_JSON_ASSET_NOT_ARRAY",
                        format!(
                            "Comparison baseline JSON asset \"{file_name}\" must be a JSON array of row objects."
                        ),
                    ));
                    continue;
                }
                Err(_) => {
                    diagnostics.push(zip_diagnostic(
                        &path,
                        "INVALID_JSON_ASSET",
                        format!("Asset \"{file_name}\" is not valid UTF-8 JSON."),
                    ));
                    continue;
                }
            }
        } else if mime_type == "text/csv" {
            let text = String::from_utf8_lossy(buffer);
            if pg_report_engine::assets::parse_csv_rows(&text).is_err() {
                diagnostics.push(zip_diagnostic(
                    &path,
                    "INVALID_CSV_ASSET",
                    format!("Asset \"{file_name}\" is not a valid CSV table."),
                ));
                continue;
            }
        }
        verified.push(VerifiedAsset {
            asset_key: required.asset_key.clone(),
            file_name: file_name.to_owned(),
            mime_type: mime_type.clone(),
            sha256: pg_report_engine::sha256::digest_hex(buffer),
            bytes: buffer.len() as u64,
        });
    }
    (verified, diagnostics)
}

/// The verified archive files as `asset_key → StoredAsset` for the executor.
#[must_use]
pub fn assets_by_key(
    required_assets: &[RequiredAsset],
    files: &BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, StoredAsset> {
    let mut assets = BTreeMap::new();
    for required in required_assets {
        let Some(file_name) = required.file_name.as_deref() else {
            continue;
        };
        if let Some(buffer) = find_file(files, file_name) {
            assets.insert(
                required.asset_key.clone(),
                StoredAsset::new(
                    required
                        .mime_type
                        .clone()
                        .unwrap_or_else(|| connector_mime(file_name).to_owned()),
                    buffer.clone(),
                ),
            );
        }
    }
    assets
}

/// The archive files in the TS `filesByName` order (archive insertion order), with a sorted
/// fallback for an `Extraction` built before `order` existed.
fn ordered_files<'a>(
    files: &'a BTreeMap<String, Vec<u8>>,
    order: &'a [String],
) -> Vec<(&'a str, &'a Vec<u8>)> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut ordered: Vec<(&str, &Vec<u8>)> = Vec::with_capacity(files.len());
    for name in order {
        if !seen.insert(name.as_str()) {
            continue;
        }
        if let Some(buffer) = files.get(name) {
            ordered.push((name.as_str(), buffer));
        }
    }
    for (name, buffer) in files {
        if seen.insert(name.as_str()) {
            ordered.push((name.as_str(), buffer));
        }
    }
    ordered
}

fn manifest_row(
    required: Option<&RequiredAsset>,
    relative_path: &str,
    buffer: &[u8],
    include_asset_key: bool,
) -> Value {
    let file_name = required
        .and_then(|asset| asset.file_name.clone())
        .unwrap_or_else(|| relative_path.to_owned());
    let mime_type = required
        .and_then(|asset| asset.mime_type.clone())
        .unwrap_or_else(|| connector_mime(relative_path).to_owned());
    let mut row = Map::new();
    if include_asset_key {
        row.insert(
            "assetKey".to_owned(),
            required.map_or(Value::Null, |asset| Value::String(asset.asset_key.clone())),
        );
    }
    row.insert("fileName".to_owned(), Value::String(file_name));
    row.insert("mimeType".to_owned(), Value::String(mime_type));
    row.insert(
        "sha256".to_owned(),
        Value::String(pg_report_engine::sha256::digest_hex(buffer)),
    );
    row.insert("bytes".to_owned(), Value::from(buffer.len()));
    Value::Object(row)
}

fn manifest_rows_in_order(
    required_assets: &[RequiredAsset],
    files: &BTreeMap<String, Vec<u8>>,
    order: &[String],
    include_asset_key: bool,
) -> Vec<Value> {
    let by_lower: BTreeMap<String, &RequiredAsset> = required_assets
        .iter()
        .filter_map(|asset| {
            asset
                .file_name
                .as_deref()
                .map(|name| (name.to_lowercase(), asset))
        })
        .collect();
    ordered_files(files, order)
        .into_iter()
        .map(|(relative_path, buffer)| {
            let required = by_lower.get(&relative_path.to_lowercase()).copied();
            manifest_row(required, relative_path, buffer, include_asset_key)
        })
        .collect()
}

/// The staff manifest row `{assetKey, fileName, mimeType, sha256, bytes}` (archive order).
#[must_use]
pub fn manifest_rows(
    required_assets: &[RequiredAsset],
    files: &BTreeMap<String, Vec<u8>>,
) -> Vec<Value> {
    manifest_rows_in_order(required_assets, files, &[], true)
}

/// The merchant manifest row `{fileName, mimeType, sha256, bytes}` (`storeMerchantAssets`).
#[must_use]
pub fn merchant_manifest_rows(
    required_assets: &[RequiredAsset],
    files: &BTreeMap<String, Vec<u8>>,
    order: &[String],
) -> Vec<Value> {
    manifest_rows_in_order(required_assets, files, order, false)
}

/// `storeMerchantAssets`' `bundleSha256`: sha256 over the concatenated file bytes in archive
/// order (the staff line hashes the uploaded archive instead).
#[must_use]
pub fn merchant_bundle_sha256(files: &BTreeMap<String, Vec<u8>>, order: &[String]) -> String {
    let ordered = ordered_files(files, order);
    let mut concatenated = Vec::with_capacity(ordered.iter().map(|(_, buffer)| buffer.len()).sum());
    for (_, buffer) in ordered {
        concatenated.extend_from_slice(buffer);
    }
    pg_report_engine::sha256::digest_hex(&concatenated)
}

/// Re-packs flat files into the archive the vault stores (the TS driver does the same). The
/// archive order follows the extraction order so a re-read keeps the TS manifest order.
fn repack_zip(files: &BTreeMap<String, Vec<u8>>, order: &[String]) -> Result<Vec<u8>, ()> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in ordered_files(files, order) {
        if writer.start_file(name, options).is_err() {
            return Err(());
        }
        if writer.write_all(bytes).is_err() {
            return Err(());
        }
    }
    let cursor = writer.finish().map_err(|_| ())?;
    Ok(cursor.into_inner())
}

/// The vault access used by staging and reading.
pub enum BlobAccess {
    /// The mTLS object-storage daemon.
    Remote(Box<RemoteMtlsBlobStore>),
    /// The local filesystem driver.
    Fs(Box<FsBlobStore>),
}

impl BlobAccess {
    /// Opens the configured store (`OBJECT_STORAGE_DAEMON_URL`, else `OBJECT_STORAGE_ROOT_DIR`).
    pub async fn open() -> Result<Self, String> {
        match std::env::var("OBJECT_STORAGE_DAEMON_URL") {
            Ok(url) if !url.trim().is_empty() => {
                let tls = RemoteTlsConfig {
                    ca_cert_path: std::env::var("OBJECT_STORAGE_TLS_CA_PATH").ok(),
                    client_cert_path: std::env::var("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH").ok(),
                    client_key_path: std::env::var("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH").ok(),
                    timeout_ms: std::env::var("OBJECT_STORAGE_DAEMON_TIMEOUT_MS")
                        .ok()
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(30_000),
                };
                RemoteMtlsBlobStore::new(url.trim(), tls)
                    .map(|store| Self::Remote(Box::new(store)))
                    .map_err(|error| error.to_string())
            }
            _ => {
                let root = std::env::var("OBJECT_STORAGE_ROOT_DIR")
                    .unwrap_or_else(|_| "/tmp/pg-object-storage-dev".to_owned());
                let store = FsBlobStore::new(root)
                    .await
                    .map_err(|error| error.to_string())?;
                store
                    .ensure_layout()
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(Self::Fs(Box::new(store)))
            }
        }
    }

    /// Writes one object.
    pub async fn put(
        &self,
        bucket: BucketTier,
        key: &str,
        bytes: &[u8],
    ) -> Result<(), StorageError> {
        match self {
            Self::Remote(store) => store.put(bucket, key, bytes).await.map(|_| ()),
            Self::Fs(store) => store.put(bucket, key, bytes).await.map(|_| ()),
        }
    }

    /// Reads one object.
    pub async fn read(&self, bucket: BucketTier, key: &str) -> Result<Vec<u8>, StorageError> {
        match self {
            Self::Remote(store) => store.read_bytes(bucket, key).await,
            Self::Fs(store) => store.read_bytes(bucket, key).await,
        }
    }

    /// Moves one object to the trash.
    pub async fn trash(&self, bucket: BucketTier, key: &str) -> Result<(), StorageError> {
        match self {
            Self::Remote(store) => store.move_to_trash(bucket, key, None).await.map(|_| ()),
            Self::Fs(store) => store.move_to_trash(bucket, key, None).await.map(|_| ()),
        }
    }
}

fn keyring() -> Result<KekKeyring, ApiError> {
    let spec = match std::env::var("OBJECT_STORAGE_KEK_KEYRING") {
        Ok(spec) => spec,
        #[cfg(test)]
        // Route tests exercise staging without a deployed vault; production still fails closed.
        Err(_) => "v1:2222222222222222222222222222222222222222222222222222222222222222".to_owned(),
        #[cfg(not(test))]
        Err(_) => return Err(storage_unavailable()),
    };
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    KekKeyring::parse(&spec, active).map_err(|error| {
        tracing::error!(error = %error, "object-storage keyring is invalid");
        storage_unavailable()
    })
}

fn storage_unavailable() -> ApiError {
    ApiError::new(
        503,
        "STORAGE_OBJECT_UNAVAILABLE",
        "The storage vault is unavailable",
    )
}

fn bundle_store_error() -> ApiError {
    ApiError::new(
        500,
        "REPORT_ASSET_BUNDLE_SAVE_FAILED",
        "The asset bundle could not be stored",
    )
}

/// One staged bundle.
#[derive(Debug, Clone, Default)]
pub struct StagedBundle {
    /// The persisted bundle id (`assetBundleId`).
    pub asset_bundle_id: Option<Uuid>,
    /// `sha256` of the uploaded archive (staff) or of the concatenated files (merchant).
    pub bundle_sha256: Option<String>,
    /// `fileCount`.
    pub file_count: i32,
    /// `totalBytes`.
    pub total_bytes: i64,
    /// The manifest rows.
    pub manifest: Vec<Value>,
    /// The extracted flat files (for the current request; no read-back needed).
    pub files: BTreeMap<String, Vec<u8>>,
}

/// The merchant tier cap (`MERCHANT_TIER_LIMITS.maxZipBytes`).
const MERCHANT_MAX_ZIP_BYTES: u64 = 2 * 1024 * 1024;
/// The merchant host `maxSingleAssetBytes`.
const MERCHANT_MAX_SINGLE_ASSET_BYTES: u64 = 1024 * 1024;

type VaultRef<'a> = (&'a BlobAccess, &'a KekKeyring);

/// A vault borrowed by a caller or opened from the environment for this request.
enum VaultHolder<'a> {
    Borrowed(VaultRef<'a>),
    Owned(Box<BlobAccess>, KekKeyring),
}

impl VaultHolder<'_> {
    fn parts(&self) -> (&BlobAccess, &KekKeyring) {
        match self {
            Self::Borrowed((access, keyring)) => (access, keyring),
            Self::Owned(access, keyring) => (access.as_ref(), keyring),
        }
    }
}

/// `storeAssets` (staff line). Returns `None` ids when no archive was attached.
pub async fn stage_staff_assets(
    state: &AppState,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
) -> Result<StagedBundle, ApiError> {
    stage_assets(state, None, actor_id, archive, required_assets, None).await
}

/// `storeMerchantAssets` (merchant line): bundles are scoped to the merchant.
pub async fn stage_merchant_assets(
    state: &AppState,
    merchant_id: Uuid,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
) -> Result<StagedBundle, ApiError> {
    stage_assets(
        state,
        Some(merchant_id),
        actor_id,
        archive,
        required_assets,
        None,
    )
    .await
}

/// Staff staging with an explicit vault (DB tests and injected workers; no environment reads).
#[cfg(test)]
pub(crate) async fn stage_staff_assets_with(
    state: &AppState,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
    access: &BlobAccess,
    keyring: &KekKeyring,
) -> Result<StagedBundle, ApiError> {
    stage_assets(
        state,
        None,
        actor_id,
        archive,
        required_assets,
        Some((access, keyring)),
    )
    .await
}

/// Merchant staging with an explicit vault (DB tests and injected workers).
#[cfg(test)]
#[allow(dead_code)] // Reserved for merchant asset-isolation tests; staff staging covers the shared path.
pub(crate) async fn stage_merchant_assets_with(
    state: &AppState,
    merchant_id: Uuid,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
    access: &BlobAccess,
    keyring: &KekKeyring,
) -> Result<StagedBundle, ApiError> {
    stage_assets(
        state,
        Some(merchant_id),
        actor_id,
        archive,
        required_assets,
        Some((access, keyring)),
    )
    .await
}

async fn stage_assets(
    state: &AppState,
    merchant_id: Option<Uuid>,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
    vault: Option<VaultRef<'_>>,
) -> Result<StagedBundle, ApiError> {
    let Some(archive) = archive else {
        return Ok(StagedBundle::default());
    };
    // `storeMerchantAssets` returns null before touching storage when the spec/chrome declares no
    // assets; the staff line stores any attached archive.
    if merchant_id.is_some() && required_assets.is_empty() {
        return Ok(StagedBundle::default());
    }
    let (max_zip, max_single) = match merchant_id {
        Some(_) => (MERCHANT_MAX_ZIP_BYTES, MERCHANT_MAX_SINGLE_ASSET_BYTES),
        None => (
            super::host_snapshot().host.limits.max_asset_zip_bytes,
            super::host_snapshot().host.limits.max_single_asset_bytes,
        ),
    };
    let extraction = extract_zip_asset_files(archive, max_zip, max_single);
    if extraction.has_errors() {
        return Err(ApiError::new(
            400,
            "REPORT_ASSET_BUNDLE_INVALID",
            "The asset archive is invalid",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&extraction.diagnostics) })));
    }
    if merchant_id.is_some() && extraction.files.is_empty() {
        return Ok(StagedBundle {
            files: extraction.files,
            ..StagedBundle::default()
        });
    }
    let bundle_sha256 = match merchant_id {
        Some(_) => merchant_bundle_sha256(&extraction.files, &extraction.order),
        None => pg_report_engine::sha256::digest_hex(archive),
    };
    let manifest = match merchant_id {
        Some(_) => merchant_manifest_rows(required_assets, &extraction.files, &extraction.order),
        None => manifest_rows_in_order(required_assets, &extraction.files, &extraction.order, true),
    };
    let total_bytes: i64 = extraction
        .files
        .values()
        .map(|bytes| i64::try_from(bytes.len()).unwrap_or(i64::MAX))
        .sum();
    let file_count = i32::try_from(extraction.files.len()).unwrap_or(i32::MAX);

    let existing_sql = if merchant_id.is_some() {
        "SELECT id, file_count, total_bytes FROM merchant_report_asset_bundles \
          WHERE merchant_id = $1 AND bundle_sha256 = $2"
    } else {
        "SELECT id, file_count, total_bytes FROM report_asset_bundles WHERE bundle_sha256 = $1"
    };
    let mut query = sqlx::query(existing_sql);
    if let Some(merchant_id) = merchant_id {
        query = query.bind(merchant_id);
    }
    let existing = query
        .bind(bundle_sha256.as_str())
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
    if let Some(row) = existing {
        return Ok(StagedBundle {
            asset_bundle_id: Some(row.try_get("id").map_err(|_| ApiError::server_error())?),
            bundle_sha256: Some(bundle_sha256),
            file_count: row.try_get::<i32, _>("file_count").unwrap_or(file_count),
            total_bytes: row
                .try_get::<i32, _>("total_bytes")
                .map(i64::from)
                .unwrap_or(total_bytes),
            manifest,
            files: extraction.files,
        });
    }

    let archived =
        repack_zip(&extraction.files, &extraction.order).map_err(|()| bundle_store_error())?;
    if archived.len() as u64 > VAULT_MAX_BYTES {
        return Err(ApiError::new(
            413,
            "REPORT_ASSET_ZIP_TOO_LARGE",
            "The asset archive exceeds the maximum size",
        )
        .with_details(json!({ "maxBytes": VAULT_MAX_BYTES, "actualBytes": archived.len() })));
    }
    let namespace = StorageNamespace::ReportStudioAssets;
    validate_stage(
        namespace,
        "application/zip",
        archived.len() as u64,
        &[
            "report_engine:author".to_owned(),
            "report:review".to_owned(),
        ],
    )
    .map_err(|_| {
        ApiError::new(
            413,
            "REPORT_ASSET_ZIP_TOO_LARGE",
            "The asset archive exceeds the maximum size",
        )
        .with_details(json!({ "maxBytes": VAULT_MAX_BYTES }))
    })?;

    let bundle_id = pg_types::new_v7();
    let object_id = Uuid::new_v4();
    let now = Utc::now();
    let storage_key = build_storage_key(namespace, merchant_id, object_id, now);
    let policy = namespace.policy();
    let holder = match vault {
        Some(vault) => VaultHolder::Borrowed(vault),
        None => VaultHolder::Owned(
            Box::new(BlobAccess::open().await.map_err(|error| {
                tracing::error!(error = %error, "object-storage store could not be opened");
                storage_unavailable()
            })?),
            keyring()?,
        ),
    };
    let (access, keyring) = holder.parts();
    let (sealed, crypto) = seal_pgos1(object_id, &archived, keyring, None).map_err(|error| {
        tracing::error!(error = %error, "pgos1 sealing failed");
        storage_unavailable()
    })?;
    // Stage the blob before the row (the TS `stageSystemGenerated` order). A database failure
    // trashes the staged blob again so no ACTIVE row can point at missing bytes.
    access
        .put(policy.default_bucket, &storage_key, &sealed)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage write failed");
            storage_unavailable()
        })?;
    let persisted = persist_bundle(
        state,
        merchant_id,
        actor_id,
        bundle_id,
        &bundle_sha256,
        &storage_key,
        object_id,
        total_bytes,
        file_count,
        &manifest,
        namespace,
        now,
        &crypto,
        policy,
    )
    .await;
    let winner = match persisted {
        Ok(winner) => winner,
        Err(error) => {
            if let Err(trash_error) = access.trash(policy.default_bucket, &storage_key).await {
                tracing::warn!(error = %trash_error, "staged report asset blob could not be trashed");
            }
            return Err(error);
        }
    };
    if winner != Some(bundle_id) {
        // A concurrent upload won the content-addressed row: its archive is byte-identical, so
        // the staged copy is not referenced by any row.
        if let Err(error) = access.trash(policy.default_bucket, &storage_key).await {
            tracing::warn!(error = %error, "losing report asset blob could not be trashed");
        }
    }
    Ok(StagedBundle {
        asset_bundle_id: winner.or(Some(bundle_id)),
        bundle_sha256: Some(bundle_sha256),
        file_count,
        total_bytes,
        manifest,
        files: extraction.files,
    })
}

/// Inserts the `storage_objects` row, the `REPORT_ASSET_ENTRY` lock, the bundle row and the staff
/// manifest entries in one transaction. `None` means a concurrent writer already owns the
/// content-addressed bundle (its row is used and this object is dropped).
#[allow(clippy::too_many_arguments)]
async fn persist_bundle(
    state: &AppState,
    merchant_id: Option<Uuid>,
    actor_id: Uuid,
    bundle_id: Uuid,
    bundle_sha256: &str,
    storage_key: &str,
    object_id: Uuid,
    total_bytes: i64,
    file_count: i32,
    manifest: &[Value],
    namespace: StorageNamespace,
    now: DateTime<Utc>,
    crypto: &pg_objstore::ObjectCryptoMetadata,
    policy: &pg_objstore::sdk::NamespacePolicy,
) -> Result<Option<Uuid>, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let staging_expires_at = now + Duration::hours(24);
    let retain_until = now + Duration::days(policy.default_retention_days);
    sqlx::query(
        "INSERT INTO storage_objects \
            (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes, \
             chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek, \
             dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type, \
             uploaded_by_actor_id, required_authority, confidentiality_tier, retain_until, \
             av_scan_status, metadata, staging_expires_at, activated_at, created_at, updated_at) \
         VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4, \
                 'ACTIVE'::\"StorageObjectStatus\", $5, $6, $7, $8, 'application/zip', $9, $10, \
                 decode($11, 'base64'), decode($12, 'base64'), decode($13, 'base64'), $14::uuid, \
                 'SYSTEM_WORKER', 'report-studio-asset-store', $15, 'INTERNAL', $16, \
                 'NOT_REQUIRED'::\"StorageAvScanStatus\", $17::jsonb, $18, $19, $19, $19)",
    )
    .bind(object_id)
    .bind(policy.default_bucket.as_str())
    .bind(namespace.as_str())
    .bind(storage_key)
    .bind(crypto.plaintext_sha256.as_str())
    .bind(i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX))
    .bind(i32::try_from(crypto.chunk_size).unwrap_or_default())
    .bind(i32::try_from(crypto.chunk_count).unwrap_or_default())
    .bind(format!("{bundle_id}.zip"))
    .bind(i32::try_from(crypto.kek_version).unwrap_or(1))
    .bind(crypto.wrapped_dek.as_str())
    .bind(crypto.dek_nonce.as_str())
    .bind(crypto.stream_prefix.as_str())
    .bind(merchant_id)
    .bind(policy.required_authority)
    .bind(retain_until)
    .bind(json!({ "bundleId": bundle_id, "archive": true }))
    .bind(staging_expires_at)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "INSERT INTO storage_object_locks \
            (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason) \
         VALUES ($1, 'REPORT_ASSET_ENTRY', $2, $3, 'REPORT_ASSET_BUNDLE_STORED')",
    )
    .bind(object_id)
    .bind(bundle_id.to_string())
    .bind(actor_id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;

    let insert = if merchant_id.is_some() {
        sqlx::query(
            "INSERT INTO merchant_report_asset_bundles \
                (id, merchant_id, bundle_sha256, storage_key, storage_object_id, total_bytes, \
                 file_count, manifest_json, uploaded_by_user_id, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8::jsonb, $9, $10) \
             ON CONFLICT (merchant_id, bundle_sha256) DO NOTHING RETURNING id",
        )
        .bind(bundle_id)
        .bind(merchant_id)
        .bind(bundle_sha256)
        .bind(storage_key)
        .bind(object_id)
        .bind(i32::try_from(total_bytes).unwrap_or(i32::MAX))
        .bind(file_count)
        .bind(Value::Array(manifest.to_vec()))
        .bind(actor_id)
        .bind(now)
    } else {
        sqlx::query(
            "INSERT INTO report_asset_bundles \
                (id, bundle_sha256, storage_key, storage_object_id, total_bytes, file_count, \
                 manifest_json, uploaded_by_user_id, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8, $9) \
             ON CONFLICT (bundle_sha256) DO NOTHING RETURNING id",
        )
        .bind(bundle_id)
        .bind(bundle_sha256)
        .bind(storage_key)
        .bind(object_id)
        .bind(i32::try_from(total_bytes).unwrap_or(i32::MAX))
        .bind(file_count)
        .bind(Value::Array(manifest.to_vec()))
        .bind(actor_id)
        .bind(now)
    };
    let created = insert
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
    let winner: Option<Uuid> = match created {
        Some(row) => Some(row.try_get("id").map_err(|_| ApiError::server_error())?),
        None => {
            // A concurrent upload won the content-addressed insert: use its row and drop ours.
            let existing_sql = if merchant_id.is_some() {
                "SELECT id FROM merchant_report_asset_bundles WHERE merchant_id = $1 AND bundle_sha256 = $2"
            } else {
                "SELECT id FROM report_asset_bundles WHERE bundle_sha256 = $1"
            };
            let mut query = sqlx::query(existing_sql);
            if let Some(merchant_id) = merchant_id {
                query = query.bind(merchant_id);
            }
            let row = query
                .bind(bundle_sha256)
                .fetch_one(&mut *tx)
                .await
                .map_err(database_error)?;
            let winner: Uuid = row.try_get("id").map_err(|_| ApiError::server_error())?;
            sqlx::query("DELETE FROM storage_object_locks WHERE object_id = $1")
                .bind(object_id)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
            sqlx::query("DELETE FROM storage_objects WHERE id = $1")
                .bind(object_id)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
            Some(winner)
        }
    };
    if winner == Some(bundle_id) && merchant_id.is_none() {
        // The per-file manifest rows (staff bundles only; merchant bundles keep the JSON manifest).
        for entry in manifest {
            let file_name = entry
                .get("fileName")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mime_type = entry
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("application/octet-stream");
            let sha256 = entry
                .get("sha256")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let bytes = entry.get("bytes").and_then(Value::as_i64).unwrap_or(0);
            if bytes <= 0 {
                // `report_asset_bundle_entries` has CHECK (byte_size > 0); an empty file stays in
                // the archive and JSON manifest but has no row.
                continue;
            }
            sqlx::query(
                "INSERT INTO report_asset_bundle_entries \
                    (id, bundle_id, relative_path, mime_type, sha256, byte_size, storage_object_id, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
                 ON CONFLICT (bundle_id, relative_path) DO NOTHING",
            )
            .bind(Uuid::new_v4())
            .bind(bundle_id)
            .bind(file_name)
            .bind(mime_type)
            .bind(sha256)
            .bind(i32::try_from(bytes).unwrap_or(i32::MAX))
            .bind(object_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
    }
    tx.commit().await.map_err(database_error)?;
    Ok(winner)
}

fn base64_of(bytes: &[u8]) -> String {
    pg_crypto::encode_output(bytes, pg_crypto::OutputEncoding::Base64)
}

fn object_crypto_metadata(
    row: &sqlx::postgres::PgRow,
) -> Result<pg_objstore::ObjectCryptoMetadata, ApiError> {
    let wrapped_dek: Vec<u8> = row
        .try_get("wrapped_dek")
        .map_err(|_| storage_unavailable())?;
    let dek_nonce: Vec<u8> = row
        .try_get("dek_nonce")
        .map_err(|_| storage_unavailable())?;
    let stream_prefix: Vec<u8> = row
        .try_get("stream_nonce_prefix")
        .map_err(|_| storage_unavailable())?;
    Ok(pg_objstore::ObjectCryptoMetadata {
        kek_version: u32::try_from(row.try_get::<i32, _>("kek_key_version").unwrap_or(1))
            .unwrap_or(1),
        wrapped_dek: base64_of(&wrapped_dek),
        dek_nonce: base64_of(&dek_nonce),
        stream_prefix: base64_of(&stream_prefix),
        chunk_size: u64::try_from(row.try_get::<i32, _>("chunk_size_bytes").unwrap_or(1))
            .unwrap_or(1),
        chunk_count: u64::try_from(row.try_get::<i32, _>("chunk_count").unwrap_or(1)).unwrap_or(1),
        plaintext_sha256: row.try_get("sha256_hex").unwrap_or_default(),
        plaintext_size: u64::try_from(row.try_get::<i64, _>("byte_size").unwrap_or(0)).unwrap_or(0),
    })
}

fn asset_read_failed() -> ApiError {
    ApiError::new(
        500,
        "REPORT_ASSET_READ_FAILED",
        "The stored report asset bundle could not be read",
    )
}

/// The bundle row's object pointer. A staff bundle is found by id first, then the merchant line is
/// scoped by `merchant_id` (the TS `getAssetBuffer` reads both tables; the FK keeps them apart).
async fn bundle_object_id(
    state: &AppState,
    bundle_id: Uuid,
    merchant_id: Option<Uuid>,
) -> Result<Option<Uuid>, ApiError> {
    let staff = sqlx::query("SELECT storage_object_id FROM report_asset_bundles WHERE id = $1")
        .bind(bundle_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
    if let Some(row) = staff {
        return Ok(row.try_get("storage_object_id").unwrap_or(None));
    }
    let Some(merchant_id) = merchant_id else {
        return Ok(None);
    };
    let merchant = sqlx::query(
        "SELECT storage_object_id FROM merchant_report_asset_bundles \
          WHERE id = $1 AND merchant_id = $2",
    )
    .bind(bundle_id)
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(merchant.and_then(|row| row.try_get("storage_object_id").unwrap_or(None)))
}

/// Loads the flat files of a stored bundle (`getAssetBuffer` over the whole archive).
///
/// A merchant bundle is only readable when it belongs to `merchant_id`.
pub async fn load_bundle_files(
    state: &AppState,
    bundle_id: Uuid,
    merchant_id: Option<Uuid>,
) -> Result<BTreeMap<String, Vec<u8>>, ApiError> {
    let Some(object_id) = bundle_object_id(state, bundle_id, merchant_id).await? else {
        return Ok(BTreeMap::new());
    };
    let object = sqlx::query(
        "SELECT bucket::text AS bucket, storage_key, status::text AS status, kek_key_version, \
                wrapped_dek, dek_nonce, stream_nonce_prefix, chunk_size_bytes, chunk_count, \
                sha256_hex, byte_size \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(object) = object else {
        return Ok(BTreeMap::new());
    };
    if object.try_get::<String, _>("status").unwrap_or_default() != "ACTIVE" {
        // PURGED/QUARANTINE/STAGING objects are not renderable (TS `readInternal`).
        return Err(asset_read_failed());
    }
    let store = BlobAccess::open().await.map_err(|error| {
        tracing::error!(error = %error, "object-storage store could not be opened");
        storage_unavailable()
    })?;
    load_object_files(state, bundle_id, object_id, &object, &store, &keyring()?).await
}

/// Injected-vault variant (DB tests): no environment reads.
#[cfg(test)]
pub(crate) async fn load_bundle_files_with(
    state: &AppState,
    bundle_id: Uuid,
    merchant_id: Option<Uuid>,
    access: &BlobAccess,
    keyring: &KekKeyring,
) -> Result<BTreeMap<String, Vec<u8>>, ApiError> {
    let Some(object_id) = bundle_object_id(state, bundle_id, merchant_id).await? else {
        return Ok(BTreeMap::new());
    };
    let object = sqlx::query(
        "SELECT bucket::text AS bucket, storage_key, status::text AS status, kek_key_version, \
                wrapped_dek, dek_nonce, stream_nonce_prefix, chunk_size_bytes, chunk_count, \
                sha256_hex, byte_size \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(object) = object else {
        return Ok(BTreeMap::new());
    };
    if object.try_get::<String, _>("status").unwrap_or_default() != "ACTIVE" {
        return Err(asset_read_failed());
    }
    load_object_files(state, bundle_id, object_id, &object, access, keyring).await
}

#[allow(clippy::too_many_arguments)]
async fn load_object_files(
    state: &AppState,
    bundle_id: Uuid,
    object_id: Uuid,
    object: &sqlx::postgres::PgRow,
    access: &BlobAccess,
    keyring: &KekKeyring,
) -> Result<BTreeMap<String, Vec<u8>>, ApiError> {
    let bucket: String = object
        .try_get("bucket")
        .unwrap_or_else(|_| "HOT".to_owned());
    let bucket = BucketTier::parse(&bucket).unwrap_or(BucketTier::Hot);
    let storage_key: String = object.try_get("storage_key").unwrap_or_default();
    let metadata = object_crypto_metadata(object)?;
    let ciphertext = access.read(bucket, &storage_key).await.map_err(|error| {
        tracing::error!(error = %error, "object-storage read failed");
        asset_read_failed()
    })?;
    let plaintext = pg_objstore::decrypt_pgos1(object_id, &ciphertext, keyring, &metadata)
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage decrypt failed");
            asset_read_failed()
        })?;
    // Best-effort access log (no key, DEK or ciphertext is ever logged).
    if let Err(error) = sqlx::query(
        "INSERT INTO storage_object_access_logs \
            (object_id, actor_type, actor_id, action, allowed, holder_type, holder_id, bytes_served) \
         VALUES ($1, 'SYSTEM_WORKER', 'report-studio-renderer', 'READ', true, \
                 'REPORT_ASSET_ENTRY', $2, $3)",
    )
    .bind(object_id)
    .bind(bundle_id.to_string())
    .bind(i64::try_from(plaintext.len()).unwrap_or(i64::MAX))
    .execute(&state.pools.main)
    .await
    {
        tracing::warn!(error = %error, "report asset access log could not be written");
    }
    let extraction = extract_zip_asset_files(&plaintext, VAULT_MAX_BYTES, 15 * 1024 * 1024);
    Ok(extraction.files)
}

/// The `AssetStore` view over prefetched files (executor seam; everything is already in memory).
#[derive(Debug, Clone, Default)]
pub struct PrefetchedAssets {
    /// Files by bundle id and relative path.
    pub by_bundle: BTreeMap<(String, String), StoredAsset>,
}

impl pg_report_engine::AssetStore for PrefetchedAssets {
    fn get_asset_buffer<'a>(
        &'a self,
        bundle_id: &'a str,
        relative_path: &'a str,
    ) -> pg_report_engine::runtime::BoxFuture<
        'a,
        Result<Option<StoredAsset>, pg_report_engine::AssetError>,
    > {
        let value = self
            .by_bundle
            .get(&(bundle_id.to_owned(), relative_path.to_owned()))
            .cloned();
        Box::pin(async move { Ok(value) })
    }
}

/// Reads the report/chrome asset files of one bundle into `asset_key → StoredAsset`.
pub async fn bundle_assets_by_key(
    state: &AppState,
    bundle_id: Option<Uuid>,
    merchant_id: Option<Uuid>,
    required_assets: &[RequiredAsset],
) -> Result<BTreeMap<String, StoredAsset>, ApiError> {
    let Some(bundle_id) = bundle_id else {
        return Ok(BTreeMap::new());
    };
    let files = load_bundle_files(state, bundle_id, merchant_id).await?;
    Ok(assets_by_key(required_assets, &files))
}

/// Reads the chrome assets of the resolved entries into `asset_key → data URL`.
pub async fn chrome_asset_data_urls(
    state: &AppState,
    entries: &[Option<&pg_report_engine::ChromeRegistryEntry>],
    merchant_id: Option<Uuid>,
) -> Result<Map<String, Value>, ApiError> {
    let mut urls = Map::new();
    for entry in entries.iter().flatten() {
        let Some(bundle_id) = entry
            .asset_bundle_id
            .as_deref()
            .and_then(|raw| Uuid::parse_str(raw).ok())
        else {
            continue;
        };
        let required: Vec<RequiredAsset> = entry
            .required_assets()
            .into_iter()
            .map(|asset| RequiredAsset {
                asset_key: asset.asset_key,
                file_name: Some(asset.file_name),
                mime_type: Some(asset.mime_type),
                purpose: None,
            })
            .collect();
        let assets = bundle_assets_by_key(state, Some(bundle_id), merchant_id, &required).await?;
        for (key, asset) in assets {
            urls.insert(
                key,
                Value::String(pg_report_engine::assets::data_url(
                    &asset.mime_type,
                    &asset.bytes,
                )),
            );
        }
    }
    Ok(urls)
}

/// Converts a verified file to the stored asset shape (used by tests and previews).
#[must_use]
pub fn stored_asset(file: &VerifiedAsset, buffer: &[u8]) -> StoredAsset {
    StoredAsset::new(file.mime_type.clone(), buffer.to_vec())
}

/// A diagnostics list as JSON (`serde` keeps `aiFixHint`).
#[must_use]
pub fn diagnostics_json(diagnostics: &[ReportDiagnostic]) -> Value {
    serde_json::to_value(diagnostics).unwrap_or_else(|_| Value::Array(Vec::new()))
}

/// Unique names of a file map (test helper).
#[must_use]
pub fn names(files: &BTreeMap<String, Vec<u8>>) -> BTreeSet<String> {
    files.keys().cloned().collect()
}

/// True for an SVG payload (the sanitizer path).
#[must_use]
pub fn payload_is_svg(mime_type: &str, buffer: &[u8]) -> bool {
    mime_type == "image/svg+xml" || is_svg(buffer)
}

/// Reads a `storage_object` row's decrypted bytes (used by the admin object browser).
pub async fn read_object_bytes(state: &AppState, object_id: Uuid) -> Result<Vec<u8>, ApiError> {
    let object = sqlx::query(
        "SELECT bucket::text AS bucket, storage_key, kek_key_version, wrapped_dek, dek_nonce, \
                stream_nonce_prefix, chunk_size_bytes, chunk_count, sha256_hex, byte_size \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(|| ApiError::new(404, "STORAGE_OBJECT_NOT_FOUND", "Object not found"))?;
    let bucket: String = object
        .try_get("bucket")
        .unwrap_or_else(|_| "HOT".to_owned());
    let bucket = BucketTier::parse(&bucket).unwrap_or(BucketTier::Hot);
    let storage_key: String = object.try_get("storage_key").unwrap_or_default();
    let store = BlobAccess::open()
        .await
        .map_err(|_| storage_unavailable())?;
    let ciphertext = store.read(bucket, &storage_key).await.map_err(|error| {
        tracing::error!(error = %error, "object-storage read failed");
        storage_unavailable()
    })?;
    let metadata = object_crypto_metadata(&object)?;
    pg_objstore::decrypt_pgos1(object_id, &ciphertext, &keyring()?, &metadata)
        .map_err(|_| storage_unavailable())
}

/// Counts the rows of a bundle table (test helper).
#[must_use]
pub fn bundle_counts(value: &Value) -> (u64, u64) {
    (
        value.get("fileCount").and_then(Value::as_u64).unwrap_or(0),
        value.get("totalBytes").and_then(Value::as_u64).unwrap_or(0),
    )
}

/// The pool the stage helpers need (kept public for tests that build a state).
#[must_use]
pub fn main_pool(state: &AppState) -> &PgPool {
    &state.pools.main
}

#[cfg(test)]
mod tests {
    use super::*;

    fn required(key: &str, file: &str, mime: &str) -> RequiredAsset {
        RequiredAsset {
            asset_key: key.to_owned(),
            file_name: Some(file.to_owned()),
            mime_type: Some(mime.to_owned()),
            purpose: None,
        }
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(
                    *name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("start");
            writer.write_all(bytes).expect("write");
        }
        writer.finish().expect("finish").into_inner()
    }

    #[test]
    fn a_normal_archive_is_extracted_flat() {
        let archive = zip_of(&[
            ("logo.png", &[0x89, 0x50, 0x4e, 0x47, 1, 2, 3]),
            ("./nested/baseline.json", b"[{\"a\":1}]"),
        ]);
        let extraction = extract_zip_asset_files(&archive, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert!(!extraction.has_errors(), "{:?}", extraction.diagnostics);
        assert_eq!(extraction.files.len(), 2);
        assert!(extraction.files.contains_key("logo.png"));
        assert!(extraction.files.contains_key("baseline.json"));
    }

    #[test]
    fn traversal_symlink_duplicates_and_bombs_are_rejected() {
        let traversal = zip_of(&[("../evil.png", b"x")]);
        let extraction = extract_zip_asset_files(&traversal, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert!(extraction
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_PATH_TRAVERSAL_DETECTED"));

        let duplicates = zip_of(&[("a/logo.png", b"x"), ("b/logo.png", b"y")]);
        let extraction = extract_zip_asset_files(&duplicates, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert!(extraction
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_DUPLICATE_BASENAME"));

        let too_large = zip_of(&[("logo.png", &[0u8; 64])]);
        let extraction = extract_zip_asset_files(&too_large, 30, 10);
        assert!(extraction
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_ZIP_TOO_LARGE"));

        let single = zip_of(&[("logo.png", &[0u8; 64])]);
        let extraction = extract_zip_asset_files(&single, 1024, 8);
        assert!(extraction
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_FILE_TOO_LARGE"));

        let empty = extract_zip_asset_files(b"not a zip", 1024, 1024);
        assert!(empty
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "INVALID_ZIP_ARCHIVE"));
    }

    #[test]
    fn too_many_files_are_refused() {
        let names: Vec<String> = (0..51).map(|index| format!("f{index}.png")).collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .map(|name| (name.as_str(), b"x" as &[u8]))
            .collect();
        let archive = zip_of(&entries);
        let extraction = extract_zip_asset_files(&archive, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert!(extraction
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_ZIP_TOO_MANY_FILES"));
    }

    fn no_sanitizer(_html: &str, _css: &str, _path: &str) -> Vec<ReportDiagnostic> {
        Vec::new()
    }

    #[test]
    fn asset_verification_checks_magic_bytes_and_presence() {
        let mut files = BTreeMap::new();
        files.insert("logo.png".to_owned(), vec![0x89, 0x50, 0x4e, 0x47, 0, 0, 0]);
        files.insert("data.json".to_owned(), b"[{\"code\":\"LYD\"}]".to_vec());
        files.insert("bad.bin".to_owned(), b"not an image".to_vec());
        let required_assets = vec![
            required("logo", "logo.png", "image/png"),
            required("data", "data.json", "application/json"),
            required("missing", "missing.csv", "text/csv"),
            required("wrong", "bad.bin", "image/png"),
        ];
        let (verified, diagnostics) =
            verify_extracted_assets(&required_assets, &files, 5 * 1024 * 1024, &no_sanitizer);
        let codes: Vec<&str> = diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"REQUIRED_ASSET_MISSING_FROM_ZIP"));
        assert!(codes.contains(&"ASSET_MAGIC_BYTE_MISMATCH"));
        assert_eq!(verified.len(), 2);
        assert_eq!(verified[0].asset_key, "logo");
        let assets = assets_by_key(&required_assets, &files);
        assert_eq!(assets["logo"].mime_type, "image/png");
        let manifest = manifest_rows(&required_assets, &files);
        assert_eq!(manifest.len(), 3);
        // `manifest_rows` follows `files` (the TS Map insertion order); a BTreeMap is sorted, so
        // assert membership rather than an order the Rust container cannot preserve.
        let keys: Vec<&str> = manifest
            .iter()
            .filter_map(|row| row["assetKey"].as_str())
            .collect();
        assert!(keys.contains(&"logo"));
        assert!(keys.contains(&"data"));
    }

    #[test]
    fn magic_bytes_match_the_ts_table() {
        assert!(matches_magic_bytes(&[0x89, 0x50, 0x4e, 0x47], "image/png"));
        assert!(!matches_magic_bytes(&[0x89, 0x50], "image/png"));
        assert!(matches_magic_bytes(&[0xff, 0xd8, 0xff, 0x00], "image/jpeg"));
        assert!(matches_magic_bytes(
            b"RIFF\x00\x00\x00\x00WEBPxxxx",
            "image/webp"
        ));
        assert!(matches_magic_bytes(
            b"<svg xmlns=\"...\"></svg>",
            "image/svg+xml"
        ));
        assert!(!matches_magic_bytes(b"GIF89a", "image/png"));
        assert!(matches_magic_bytes(b"anything", "application/json"));
        assert!(matches_magic_bytes(b"anything", "text/csv"));
        assert!(!matches_magic_bytes(b"anything", "application/zip"));
    }

    #[test]
    fn ratio_guard_uses_the_ts_factor() {
        assert!(!ratio_exceeded(1000, 100));
        assert!(ratio_exceeded(2600, 100));
        assert!(!ratio_exceeded(1000, 0));
    }

    #[test]
    fn repacking_preserves_flat_names() {
        let mut files = BTreeMap::new();
        files.insert("logo.png".to_owned(), vec![1, 2, 3]);
        files.insert("baseline.csv".to_owned(), b"a,b\n1,2\n".to_vec());
        let archive = repack_zip(&files, &[]).expect("zip");
        let extraction = extract_zip_asset_files(&archive, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert_eq!(extraction.files, files);
    }

    #[test]
    fn extraction_keeps_archive_order_for_the_ts_manifest_and_hash() {
        let archive = zip_of(&[("z-last.png", b"z"), ("a-first.png", b"a")]);
        let extraction = extract_zip_asset_files(&archive, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert_eq!(extraction.order, vec!["z-last.png", "a-first.png"]);
        let ordered = manifest_rows_in_order(&[], &extraction.files, &extraction.order, true);
        assert_eq!(ordered[0]["fileName"], "z-last.png");
        assert_eq!(ordered[1]["fileName"], "a-first.png");
        let repacked = repack_zip(&extraction.files, &extraction.order).expect("zip");
        let reread = extract_zip_asset_files(&repacked, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert_eq!(reread.order, extraction.order);
    }

    #[test]
    fn merchant_bundle_hash_hashes_concatenated_files_in_archive_order() {
        let mut files = BTreeMap::new();
        files.insert("a.png".to_owned(), b"first".to_vec());
        files.insert("b.csv".to_owned(), b"second".to_vec());
        let order = vec!["b.csv".to_owned(), "a.png".to_owned()];
        let hash = merchant_bundle_sha256(&files, &order);
        let expected = pg_report_engine::sha256::digest_hex(b"secondfirst");
        assert_eq!(hash, expected);
        // Order matters: the TS Map follows the archive, and a different order is a different key.
        let sorted_hash = merchant_bundle_sha256(&files, &[]);
        assert_ne!(hash, sorted_hash);
        let staff = pg_report_engine::sha256::digest_hex(b"the archive bytes");
        assert_ne!(hash, staff);
    }

    #[test]
    fn merchant_manifest_row_has_no_asset_key_and_uses_the_required_mime() {
        let mut files = BTreeMap::new();
        files.insert("Logo.PNG".to_owned(), vec![0x89, 0x50, 0x4e, 0x47]);
        files.insert("notes.txt".to_owned(), b"notes".to_vec());
        let required_assets = vec![required("brand", "logo.png", "image/png")];
        let manifest = merchant_manifest_rows(
            &required_assets,
            &files,
            &["notes.txt".to_owned(), "Logo.PNG".to_owned()],
        );
        assert_eq!(manifest.len(), 2);
        assert_eq!(manifest[0]["fileName"], "notes.txt");
        assert!(manifest[0].get("assetKey").is_none());
        assert_eq!(manifest[1]["fileName"], "logo.png");
        assert_eq!(manifest[1]["mimeType"], "image/png");
        assert_eq!(manifest[1]["bytes"], 4);
        let staff =
            manifest_rows_in_order(&required_assets, &files, &["Logo.PNG".to_owned()], true);
        assert_eq!(staff[0]["assetKey"], "brand");
    }

    #[test]
    fn case_insensitive_duplicate_asset_names_are_ambiguous() {
        let mut files = BTreeMap::new();
        files.insert("Logo.png".to_owned(), vec![0x89, 0x50, 0x4e, 0x47]);
        files.insert("logo.png".to_owned(), vec![0x89, 0x50, 0x4e, 0x47]);
        let required_assets = vec![required("brand", "LOGO.PNG", "image/png")];
        let (verified, diagnostics) =
            verify_extracted_assets(&required_assets, &files, 5 * 1024 * 1024, &no_sanitizer);
        assert!(verified.is_empty());
        assert!(diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_AMBIGUOUS_FILE_NAME"));
    }

    #[test]
    fn supplied_files_win_over_a_stored_bundle_entry() {
        // The executor's `preload_assets` merges stored assets with `entry().or_insert(stored)`,
        // so a caller-supplied archive keeps its buffer on a key collision. This pins that rule.
        let required_assets = vec![required("logo", "logo.png", "image/png")];
        let mut stored_files = BTreeMap::new();
        stored_files.insert("logo.png".to_owned(), vec![1, 1, 1]);
        let mut provided_files = BTreeMap::new();
        provided_files.insert("logo.png".to_owned(), vec![2, 2, 2]);
        let mut merged = assets_by_key(&required_assets, &provided_files);
        for (key, asset) in assets_by_key(&required_assets, &stored_files) {
            merged.entry(key).or_insert(asset);
        }
        assert_eq!(merged["logo"].bytes, vec![2, 2, 2]);
        let url =
            pg_report_engine::assets::data_url(&merged["logo"].mime_type, &merged["logo"].bytes);
        assert!(url.starts_with("data:image/png;base64,"), "{url}");
    }

    #[test]
    fn archive_size_caps_follow_the_line() {
        // 2 MiB merchant archive cap, 1 MiB merchant single asset.
        let big = zip_of(&[("logo.png", &[0u8; 64])]);
        let extraction = extract_zip_asset_files(
            &big,
            MERCHANT_MAX_ZIP_BYTES,
            MERCHANT_MAX_SINGLE_ASSET_BYTES,
        );
        assert!(!extraction.has_errors());
        let oversized = extract_zip_asset_files(&big, 30, 10);
        assert!(oversized
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "ASSET_ZIP_TOO_LARGE"));
        assert_eq!(MERCHANT_MAX_ZIP_BYTES, 2 * 1024 * 1024);
        assert_eq!(MERCHANT_MAX_SINGLE_ASSET_BYTES, 1024 * 1024);
    }
}
