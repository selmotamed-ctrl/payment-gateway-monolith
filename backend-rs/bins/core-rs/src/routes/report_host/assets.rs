//! Report Studio asset bundles: ZIP extraction, validation, vault staging and loading.
//!
//! Ports:
//! - `extractZipAssetFiles` (`lib/reportEngineSdk/verifier/AssetBundleValidator.ts`): 15 MiB archive
//!   cap, at most 50 entries, flat unique names, no traversal/symlinks, 25:1 compression ratio,
//!   a per-file cap and a total uncompressed cap of five archives;
//! - `verifyExtractedAssetsAgainstSpec`: declared assets present, MIME magic bytes, SVG sanitizer
//!   hand-off, JSON comparison arrays and CSV parseability;
//! - `storeAssets` (`api/internal/adminReportEngine.ts`) and `storeMerchantAssets`
//!   (`api/internal/merchantReportEngine.ts`): content-addressed bundle rows, the archive staged in
//!   the shared vault (`REPORT_STUDIO_ASSETS`, pgos1), a `REPORT_ASSET_ENTRY` lock, and the
//!   `report_asset_bundle_entries` manifest;
//! - `ObjectStorageReportAssetStorage.getAssetBuffer`: the archive is read back, decrypted and
//!   unzipped in memory.
//!
//! Deviations from TS (documented in `DEVIATIONS.md`): a bundle whose archive exceeds the
//! namespace cap (10 MiB) answers `413 REPORT_ASSET_ZIP_TOO_LARGE` before staging instead of a
//! storage-layer 500; pre-v36 local-directory bundles are not readable (the vault is required).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use chrono::{Duration, Utc};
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
        let buffer = match find_file(files, file_name) {
            Some(buffer) => buffer,
            None => {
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
        let mime_type = required
            .mime_type
            .clone()
            .unwrap_or_else(|| connector_mime(file_name).to_owned());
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

/// The manifest row `{assetKey, fileName, mimeType, sha256, bytes}`.
#[must_use]
pub fn manifest_rows(
    required_assets: &[RequiredAsset],
    files: &BTreeMap<String, Vec<u8>>,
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
    files
        .iter()
        .map(|(relative_path, buffer)| {
            let required = by_lower.get(&relative_path.to_lowercase());
            let file_name = required
                .and_then(|asset| asset.file_name.clone())
                .unwrap_or_else(|| relative_path.clone());
            let mime_type = required
                .and_then(|asset| asset.mime_type.clone())
                .unwrap_or_else(|| connector_mime(relative_path).to_owned());
            json!({
                "assetKey": required.map_or(Value::Null, |asset| Value::String(asset.asset_key.clone())),
                "fileName": file_name,
                "mimeType": mime_type,
                "sha256": pg_report_engine::sha256::digest_hex(buffer),
                "bytes": buffer.len(),
            })
        })
        .collect()
}

/// Re-packs flat files into the archive the vault stores (the TS driver does the same).
fn repack_zip(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, ()> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in files {
        if writer.start_file(name.as_str(), options).is_err() {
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
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING").map_err(|_| storage_unavailable())?;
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
    /// `sha256` of the uploaded archive.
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

/// `storeAssets` (staff line). Returns `None` ids when no archive was attached.
pub async fn stage_staff_assets(
    state: &AppState,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
) -> Result<StagedBundle, ApiError> {
    stage_assets(state, None, actor_id, archive, required_assets).await
}

/// `storeMerchantAssets` (merchant line): bundles are scoped to the merchant.
pub async fn stage_merchant_assets(
    state: &AppState,
    merchant_id: Uuid,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
) -> Result<StagedBundle, ApiError> {
    stage_assets(state, Some(merchant_id), actor_id, archive, required_assets).await
}

#[allow(clippy::too_many_lines)]
async fn stage_assets(
    state: &AppState,
    merchant_id: Option<Uuid>,
    actor_id: Uuid,
    archive: Option<&[u8]>,
    required_assets: &[RequiredAsset],
) -> Result<StagedBundle, ApiError> {
    let Some(archive) = archive else {
        return Ok(StagedBundle::default());
    };
    let max_zip = if merchant_id.is_some() {
        2 * 1024 * 1024
    } else {
        15 * 1024 * 1024
    };
    let extraction = extract_zip_asset_files(archive, max_zip, max_zip);
    if extraction.has_errors() {
        return Err(ApiError::new(
            400,
            "REPORT_ASSET_BUNDLE_INVALID",
            "The asset archive is invalid",
        )
        .with_details(json!({ "diagnostics": extraction.diagnostics })));
    }
    let bundle_sha256 = pg_report_engine::sha256::digest_hex(archive);
    let manifest = manifest_rows(required_assets, &extraction.files);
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
            file_count: row.try_get("file_count").unwrap_or(file_count),
            total_bytes: row.try_get("total_bytes").unwrap_or(total_bytes),
            manifest,
            files: extraction.files,
        });
    }

    let archived = repack_zip(&extraction.files).map_err(|()| bundle_store_error())?;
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
        &["report_engine:author".to_owned()],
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
    let (sealed, crypto) =
        seal_pgos1(object_id, &archived, &keyring()?, None).map_err(|error| {
            tracing::error!(error = %error, "pgos1 sealing failed");
            storage_unavailable()
        })?;
    let policy = namespace.policy();
    let original_filename = format!("{bundle_id}.zip");
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    sqlx::query(
        "INSERT INTO storage_objects \
            (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes, \
             chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek, \
             dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type, \
             uploaded_by_actor_id, required_authority, confidentiality_tier, av_scan_status, \
             metadata, activated_at, created_at, updated_at) \
         VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4, \
                 'ACTIVE'::\"StorageObjectStatus\", $5, $6, $7, $8, 'application/zip', $9, $10, \
                 decode($11, 'base64'), decode($12, 'base64'), decode($13, 'base64'), $14::uuid, \
                 $15, $16, $17, 'INTERNAL', 'NOT_REQUIRED'::\"StorageAvScanStatus\", $18::jsonb, \
                 $19, $19, $19)",
    )
    .bind(object_id)
    .bind(policy.default_bucket.as_str())
    .bind(namespace.as_str())
    .bind(storage_key.as_str())
    .bind(crypto.plaintext_sha256.as_str())
    .bind(i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX))
    .bind(i32::try_from(crypto.chunk_size).unwrap_or_default())
    .bind(i32::try_from(crypto.chunk_count).unwrap_or_default())
    .bind(original_filename.as_str())
    .bind(i32::try_from(crypto.kek_version).unwrap_or(1))
    .bind(crypto.wrapped_dek.as_str())
    .bind(crypto.dek_nonce.as_str())
    .bind(crypto.stream_prefix.as_str())
    .bind(merchant_id)
    .bind(if merchant_id.is_some() {
        "MERCHANT"
    } else {
        "ADMIN"
    })
    .bind(actor_id)
    .bind(policy.required_authority)
    .bind(json!({ "bundleId": bundle_id, "archive": true }))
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
        .bind(bundle_sha256.as_str())
        .bind(storage_key.as_str())
        .bind(object_id)
        .bind(total_bytes)
        .bind(file_count)
        .bind(Value::Array(manifest.clone()))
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
        .bind(bundle_sha256.as_str())
        .bind(storage_key.as_str())
        .bind(object_id)
        .bind(total_bytes)
        .bind(file_count)
        .bind(Value::Array(manifest.clone()))
        .bind(actor_id)
        .bind(now)
    };
    let created = insert
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
    let created_some = created.is_some();
    let winner: Uuid = match created {
        Some(row) => row.try_get("id").map_err(|_| ApiError::server_error())?,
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
                .bind(bundle_sha256.as_str())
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
            winner
        }
    };
    if created_some {
        // The per-file manifest rows (staff bundles only; merchant bundles have one table).
        if merchant_id.is_none() {
            for entry in &manifest {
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
        let store = BlobAccess::open().await.map_err(|error| {
            tracing::error!(error = %error, "object-storage store could not be opened");
            storage_unavailable()
        })?;
        store
            .put(policy.default_bucket, &storage_key, &sealed)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "object-storage write failed");
                storage_unavailable()
            })?;
    } else {
        tx.commit().await.map_err(database_error)?;
    }
    Ok(StagedBundle {
        asset_bundle_id: Some(winner),
        bundle_sha256: Some(bundle_sha256),
        file_count,
        total_bytes,
        manifest,
        files: extraction.files,
    })
}

/// Loads the flat files of a stored bundle (`getAssetBuffer` over the whole archive).
///
/// A merchant bundle is only readable when it belongs to `merchant_id`.
pub async fn load_bundle_files(
    state: &AppState,
    bundle_id: Uuid,
    merchant_id: Option<Uuid>,
) -> Result<BTreeMap<String, Vec<u8>>, ApiError> {
    let row = if let Some(merchant_id) = merchant_id {
        sqlx::query(
            "SELECT storage_object_id FROM merchant_report_asset_bundles \
              WHERE id = $1 AND merchant_id = $2",
        )
        .bind(bundle_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?
    } else {
        sqlx::query("SELECT storage_object_id FROM report_asset_bundles WHERE id = $1")
            .bind(bundle_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?
    };
    let Some(row) = row else {
        return Ok(BTreeMap::new());
    };
    let object_id: Option<Uuid> = row.try_get("storage_object_id").unwrap_or(None);
    let Some(object_id) = object_id else {
        return Ok(BTreeMap::new());
    };
    let object = sqlx::query(
        "SELECT bucket::text AS bucket, storage_key, kek_key_version, wrapped_dek, dek_nonce, \
                stream_nonce_prefix, chunk_size_bytes, chunk_count, sha256_hex, byte_size \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(object) = object else {
        return Ok(BTreeMap::new());
    };
    let bucket: String = object
        .try_get("bucket")
        .unwrap_or_else(|_| "HOT".to_owned());
    let bucket = BucketTier::parse(&bucket).unwrap_or(BucketTier::Hot);
    let storage_key: String = object.try_get("storage_key").unwrap_or_default();
    let store = BlobAccess::open().await.map_err(|error| {
        tracing::error!(error = %error, "object-storage store could not be opened");
        storage_unavailable()
    })?;
    let ciphertext = store.read(bucket, &storage_key).await.map_err(|error| {
        tracing::error!(error = %error, "object-storage read failed");
        ApiError::new(
            500,
            "REPORT_ASSET_READ_FAILED",
            "The stored report asset bundle could not be read",
        )
    })?;
    let metadata = pg_objstore::ObjectCryptoMetadata {
        kek_version: u32::try_from(object.try_get::<i32, _>("kek_key_version").unwrap_or(1))
            .unwrap_or(1),
        wrapped_dek: object.try_get("wrapped_dek").unwrap_or_default(),
        dek_nonce: object.try_get("dek_nonce").unwrap_or_default(),
        stream_prefix: object.try_get("stream_nonce_prefix").unwrap_or_default(),
        chunk_size: u64::try_from(object.try_get::<i32, _>("chunk_size_bytes").unwrap_or(1))
            .unwrap_or(1),
        chunk_count: u64::try_from(object.try_get::<i32, _>("chunk_count").unwrap_or(1))
            .unwrap_or(1),
        plaintext_sha256: object.try_get("sha256_hex").unwrap_or_default(),
        plaintext_size: u64::try_from(object.try_get::<i64, _>("byte_size").unwrap_or(0))
            .unwrap_or(0),
    };
    let plaintext = pg_objstore::decrypt_pgos1(object_id, &ciphertext, &keyring()?, &metadata)
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage decrypt failed");
            ApiError::new(
                500,
                "REPORT_ASSET_READ_FAILED",
                "The stored report asset bundle could not be read",
            )
        })?;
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

/// Keeps `Utc`/`Duration` imports meaningful for the staging TTL constant used by tests.
#[allow(dead_code)]
fn staging_ttl() -> (chrono::DateTime<Utc>, chrono::DateTime<Utc>) {
    let now = Utc::now();
    (now, now + Duration::minutes(30))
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
    let metadata = pg_objstore::ObjectCryptoMetadata {
        kek_version: u32::try_from(object.try_get::<i32, _>("kek_key_version").unwrap_or(1))
            .unwrap_or(1),
        wrapped_dek: object.try_get("wrapped_dek").unwrap_or_default(),
        dek_nonce: object.try_get("dek_nonce").unwrap_or_default(),
        stream_prefix: object.try_get("stream_nonce_prefix").unwrap_or_default(),
        chunk_size: u64::try_from(object.try_get::<i32, _>("chunk_size_bytes").unwrap_or(1))
            .unwrap_or(1),
        chunk_count: u64::try_from(object.try_get::<i32, _>("chunk_count").unwrap_or(1))
            .unwrap_or(1),
        plaintext_sha256: object.try_get("sha256_hex").unwrap_or_default(),
        plaintext_size: u64::try_from(object.try_get::<i64, _>("byte_size").unwrap_or(0))
            .unwrap_or(0),
    };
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
        let archive = repack_zip(&files).expect("zip");
        let extraction = extract_zip_asset_files(&archive, 15 * 1024 * 1024, 5 * 1024 * 1024);
        assert_eq!(extraction.files, files);
    }
}
