//! Remote blob store over mTLS (core → object-storage daemon).
//!
//! Port of `deploy/object-storage-daemon/src/shared/blobStore.ts` `RemoteMtlsBlobStore`.
//! The wire contract is the daemon's `/v1/*` API (chapter 2 §7).

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::Instant;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::blob_store::{BlobHealthReport, BlobListEntry, BlobStore, BucketTier, StorageError};
use crate::plane::ExecutionPlane;

/// The largest blob the daemon may return: the 1 GiB `BACKUP_ARTIFACTS` maximum plus the pgos1
/// frame overhead.
const MAX_REMOTE_BLOB_BYTES: usize = 1024 * 1024 * 1024 + 64 * 1024 * 1024;
/// A small control-plane answer (`/v1/purge-trash`, `/v1/health`).
const MAX_SMALL_JSON_BYTES: usize = 64 * 1024;
/// `/v1/list` can enumerate a whole bucket.
const MAX_LIST_JSON_BYTES: usize = 256 * 1024 * 1024;
/// How much of a failed answer is copied into the error message.
const MAX_ERROR_BODY_BYTES: usize = 4 * 1024;

/// Whether a daemon URL host is local enough for a plaintext test deployment.
fn is_loopback_host(host: Option<&str>) -> bool {
    let host = match host {
        Some(host) => host,
        None => return false,
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// Read a response body with a hard cap. A compromised or misconfigured daemon cannot stream an
/// unbounded answer into core memory.
async fn read_body_capped(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, StorageError> {
    let mut stream = response.bytes_stream();
    let mut collected: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk
            .map_err(|error| io_error(format!("object-storage response read failed: {error}")))?;
        if collected.len().saturating_add(chunk.len()) > limit {
            return Err(StorageError::ResponseTooLarge(limit));
        }
        collected.extend_from_slice(&chunk);
    }
    Ok(collected)
}

/// Collect at most `limit` bytes of a failed answer for the error message. Never fails itself.
async fn read_error_preview(response: reqwest::Response, limit: usize) -> String {
    let mut stream = response.bytes_stream();
    let mut collected: Vec<u8> = Vec::new();
    while let Some(Ok(chunk)) = stream.next().await {
        if collected.len() >= limit {
            break;
        }
        let take = (limit - collected.len()).min(chunk.len());
        collected.extend_from_slice(&chunk[..take]);
        if collected.len() >= limit {
            break;
        }
    }
    String::from_utf8_lossy(&collected).into_owned()
}

#[derive(Debug, Clone, Default)]
pub struct RemoteTlsConfig {
    pub ca_cert_path: Option<String>,
    pub client_cert_path: Option<String>,
    pub client_key_path: Option<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone)]
pub struct RemoteMtlsBlobStore {
    base_url: String,
    client: Client,
    timeout_ms: u64,
    /// The vault plane this client is allowed to address (`/v1/planes/{plane}/...`).
    plane: ExecutionPlane,
}

#[derive(Debug, Deserialize)]
struct ListResponse {
    #[serde(default)]
    items: Vec<BlobListEntry>,
}

#[derive(Debug, Deserialize)]
struct PurgeResponse {
    #[serde(rename = "purgedCount", default)]
    purged_count: u64,
}

impl RemoteMtlsBlobStore {
    /// Connect to the daemon.
    ///
    /// A plaintext `http://` URL is accepted only for a loopback host. Every other destination must
    /// be `https://` with the three TLS paths, mirroring the `createBlobStore` production guard in
    /// `core-back/lib/objectStorageSdk/blobStore.ts`.
    pub fn new(base_url: &str, tls: RemoteTlsConfig) -> Result<Self, StorageError> {
        Self::build(base_url, tls, false, ExecutionPlane::from_env())
    }

    /// Explicit opt-in for a plaintext daemon on a non-loopback host (an isolated test deployment
    /// that also sets `OBJECT_STORAGE_ALLOW_INSECURE_HTTP=true`).
    pub fn new_with_insecure_http(
        base_url: &str,
        tls: RemoteTlsConfig,
    ) -> Result<Self, StorageError> {
        Self::build(base_url, tls, true, ExecutionPlane::from_env())
    }

    /// Connect a plane-scoped client. Every blob/list/trash request targets
    /// `/v1/planes/{PLANE}/...`; the daemon's ACL must allow the client identity for that plane.
    pub fn new_for_plane(
        base_url: &str,
        tls: RemoteTlsConfig,
        plane: ExecutionPlane,
    ) -> Result<Self, StorageError> {
        Self::build(base_url, tls, false, plane)
    }

    pub fn new_for_plane_with_insecure_http(
        base_url: &str,
        tls: RemoteTlsConfig,
        plane: ExecutionPlane,
    ) -> Result<Self, StorageError> {
        Self::build(base_url, tls, true, plane)
    }

    fn build(
        base_url: &str,
        tls: RemoteTlsConfig,
        allow_insecure_http: bool,
        plane: ExecutionPlane,
    ) -> Result<Self, StorageError> {
        let parsed = reqwest::Url::parse(base_url).map_err(|error| {
            StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("OBJECT_STORAGE_DAEMON_URL is not a URL: {error}"),
            ))
        })?;
        let secure = match parsed.scheme() {
            "https" => true,
            "http" => false,
            other => {
                return Err(StorageError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("OBJECT_STORAGE_DAEMON_URL uses unsupported scheme '{other}'"),
                )))
            }
        };
        if !secure && !allow_insecure_http && !is_loopback_host(parsed.host_str()) {
            return Err(StorageError::InsecureTransport(
                parsed.host_str().unwrap_or("(no host)").to_owned(),
            ));
        }
        let timeout_ms = if tls.timeout_ms == 0 {
            30_000
        } else {
            tls.timeout_ms
        };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut builder = Client::builder()
            .timeout(std::time::Duration::from_millis(timeout_ms))
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .redirect(reqwest::redirect::Policy::none());
        if secure {
            let ca = required_path(&tls.ca_cert_path, "OBJECT_STORAGE_TLS_CA_PATH")?;
            let cert = required_path(&tls.client_cert_path, "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH")?;
            let key = required_path(&tls.client_key_path, "OBJECT_STORAGE_TLS_CLIENT_KEY_PATH")?;
            let mut pem = std::fs::read(&cert)?;
            pem.extend_from_slice(&std::fs::read(&key)?);
            let identity = reqwest::Identity::from_pem(&pem)
                .map_err(|error| StorageError::Io(std::io::Error::other(error)))?;
            // A bundle, because a deployment CA file may hold more than one root.
            for certificate in reqwest::Certificate::from_pem_bundle(&std::fs::read(ca)?)
                .map_err(|error| StorageError::Io(std::io::Error::other(error)))?
            {
                builder = builder.add_root_certificate(certificate);
            }
            builder = builder
                .identity(identity)
                .min_tls_version(reqwest::tls::Version::TLS_1_3);
        }
        let client = builder
            .build()
            .map_err(|error| StorageError::Io(std::io::Error::other(error)))?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            client,
            timeout_ms,
            plane,
        })
    }

    /// Plane-scoped data API URL (`/v1/planes/{PLANE}{suffix}` where suffix starts with `/blobs/...`).
    fn plane_url(&self, suffix: &str) -> String {
        format!(
            "{}/v1/planes/{}{}",
            self.base_url,
            self.plane.as_str(),
            suffix
        )
    }

    #[must_use]
    pub fn plane(&self) -> ExecutionPlane {
        self.plane
    }
}

fn required_path(value: &Option<String>, label: &str) -> Result<std::path::PathBuf, StorageError> {
    let path =
        value
            .as_deref()
            .filter(|path| !path.is_empty())
            .ok_or_else(|| {
                StorageError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("OBJECT_STORAGE_TLS_INCOMPLETE: {label} is required for an https daemon URL"),
        ))
            })?;
    let path = Path::new(path);
    if !path.is_file() {
        return Err(StorageError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("OBJECT_STORAGE_TLS_UNREADABLE: cannot read {label}"),
        )));
    }
    Ok(path.to_path_buf())
}

fn encode_segment(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

fn encode_path(path: &str) -> String {
    path.split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn io_error(message: String) -> StorageError {
    StorageError::Io(std::io::Error::other(message))
}

#[async_trait]
impl BlobStore for RemoteMtlsBlobStore {
    async fn put(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        data: &[u8],
    ) -> Result<(u64, String), StorageError> {
        let safe = crate::blob_store::sanitize_rel_path(rel_path)?;
        let digest = Sha256::digest(data);
        let sha = hex::encode(digest);
        let response = self
            .client
            .put(self.plane_url(&format!(
                "/blobs/{}/{}",
                bucket.as_str(),
                encode_path(&safe)
            )))
            .header("content-type", "application/octet-stream")
            .header("x-content-sha256", &sha)
            .body(data.to_vec())
            .send()
            .await
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore PUT failed: {error}")))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = read_error_preview(response, MAX_ERROR_BODY_BYTES).await;
            return Err(io_error(format!(
                "RemoteMtlsBlobStore PUT failed ({status}): {body}"
            )));
        }
        Ok((data.len() as u64, sha))
    }

    async fn read_bytes(
        &self,
        bucket: BucketTier,
        rel_path: &str,
    ) -> Result<Vec<u8>, StorageError> {
        let safe = crate::blob_store::sanitize_rel_path(rel_path)?;
        let response = self
            .client
            .get(self.plane_url(&format!(
                "/blobs/{}/{}",
                bucket.as_str(),
                encode_path(&safe)
            )))
            .send()
            .await
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore GET failed: {error}")))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Err(StorageError::NotFound);
        }
        if !response.status().is_success() {
            let status = response.status();
            return Err(io_error(format!(
                "RemoteMtlsBlobStore GET failed ({status})"
            )));
        }
        read_body_capped(response, MAX_REMOTE_BLOB_BYTES).await
    }

    async fn stat(&self, bucket: BucketTier, rel_path: &str) -> Result<(bool, u64), StorageError> {
        let safe = crate::blob_store::sanitize_rel_path(rel_path)?;
        let response = self
            .client
            .head(self.plane_url(&format!(
                "/blobs/{}/{}",
                bucket.as_str(),
                encode_path(&safe)
            )))
            .send()
            .await
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore HEAD failed: {error}")))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok((false, 0));
        }
        if !response.status().is_success() {
            return Err(io_error(format!(
                "RemoteMtlsBlobStore HEAD failed ({})",
                response.status()
            )));
        }
        let size = response
            .headers()
            .get("x-blob-byte-size")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .or_else(|| response.content_length())
            .unwrap_or(0);
        Ok((true, size))
    }

    async fn move_to_trash(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        trash_date_iso: Option<&str>,
    ) -> Result<(), StorageError> {
        let safe = crate::blob_store::sanitize_rel_path(rel_path)?;
        let response = self
            .client
            .post(self.plane_url(&format!(
                "/trash/{}/{}",
                bucket.as_str(),
                encode_path(&safe)
            )))
            .json(&serde_json::json!({ "trashDateIso": trash_date_iso }))
            .send()
            .await
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore trash failed: {error}")))?;
        if !response.status().is_success() {
            return Err(io_error(format!(
                "RemoteMtlsBlobStore trash failed ({})",
                response.status()
            )));
        }
        Ok(())
    }

    async fn purge_trash_older_than(&self, cutoff_date_iso: &str) -> Result<u64, StorageError> {
        let response = self
            .client
            .post(self.plane_url("/purge-trash"))
            .json(&serde_json::json!({ "cutoffDateIso": cutoff_date_iso }))
            .send()
            .await
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore purge failed: {error}")))?;
        if !response.status().is_success() {
            return Err(io_error(format!(
                "RemoteMtlsBlobStore purge failed ({})",
                response.status()
            )));
        }
        let body = read_body_capped(response, MAX_SMALL_JSON_BYTES).await?;
        let parsed: PurgeResponse = serde_json::from_slice(&body)
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore purge response: {error}")))?;
        Ok(parsed.purged_count)
    }

    async fn list(
        &self,
        bucket: BucketTier,
        prefix: &str,
    ) -> Result<Vec<BlobListEntry>, StorageError> {
        let mut url = self.plane_url(&format!("/list/{}", bucket.as_str()));
        if !prefix.is_empty() {
            url.push_str("?prefix=");
            url.push_str(&encode_segment(prefix));
        }
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore list failed: {error}")))?;
        if !response.status().is_success() {
            return Err(io_error(format!(
                "RemoteMtlsBlobStore list failed ({})",
                response.status()
            )));
        }
        let body = read_body_capped(response, MAX_LIST_JSON_BYTES).await?;
        let parsed: ListResponse = serde_json::from_slice(&body)
            .map_err(|error| io_error(format!("RemoteMtlsBlobStore list response: {error}")))?;
        Ok(parsed.items)
    }

    async fn health_check(&self) -> BlobHealthReport {
        let started = Instant::now();
        let base = BlobHealthReport {
            ok: false,
            mode: "REMOTE_MTLS".to_owned(),
            root_dir_or_url: self.base_url.clone(),
            free_bytes: 0,
            latency_ms: 0.0,
            error: None,
        };
        let result = async {
            let response = self
                .client
                .get(self.plane_url("/health"))
                .send()
                .await
                .map_err(|error| error.to_string())?;
            if !response.status().is_success() {
                return Err(format!("HTTP {}", response.status()));
            }
            let body = read_body_capped(response, MAX_SMALL_JSON_BYTES)
                .await
                .map_err(|error| error.to_string())?;
            let value: serde_json::Value =
                serde_json::from_slice(&body).map_err(|error| error.to_string())?;
            let ok = value
                .get("ok")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let free = value
                .get("freeBytes")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            Ok::<(bool, u64), String>((ok, free))
        }
        .await;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        let latency_ms = (latency_ms * 100.0).round() / 100.0;
        match result {
            Ok((ok, free)) => BlobHealthReport {
                ok,
                free_bytes: free,
                latency_ms,
                error: (!ok).then(|| "daemon reported unhealthy".to_owned()),
                ..base
            },
            Err(error) => BlobHealthReport {
                latency_ms,
                error: Some(error),
                ..base
            },
        }
    }
}

impl RemoteMtlsBlobStore {
    #[must_use]
    pub fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_clients_target_the_plane_prefixed_api() {
        let tls = RemoteTlsConfig::default();
        let live = RemoteMtlsBlobStore::new_for_plane(
            "http://127.0.0.1:4095",
            tls.clone(),
            ExecutionPlane::Live,
        )
        .expect("live");
        let sandbox = RemoteMtlsBlobStore::new_for_plane_with_insecure_http(
            "http://127.0.0.1:4095",
            tls,
            ExecutionPlane::Sandbox,
        )
        .expect("sandbox");
        assert_eq!(live.plane(), ExecutionPlane::Live);
        assert_eq!(
            live.plane_url("/blobs/HOT/a.bin"),
            "http://127.0.0.1:4095/v1/planes/LIVE/blobs/HOT/a.bin"
        );
        assert_eq!(
            sandbox.plane_url("/purge-trash"),
            "http://127.0.0.1:4095/v1/planes/SANDBOX/purge-trash"
        );
        assert_eq!(
            sandbox.plane_url("/health"),
            "http://127.0.0.1:4095/v1/planes/SANDBOX/health"
        );
    }

    #[test]
    fn encodes_paths_without_losing_segments() {
        assert_eq!(encode_path("2026/11/a b.png"), "2026/11/a%20b.png");
        assert_eq!(encode_path("a+b"), "a%2Bb");
    }

    #[test]
    fn plaintext_daemons_need_loopback_or_an_explicit_opt_in() {
        let tls = RemoteTlsConfig::default();
        assert!(matches!(
            RemoteMtlsBlobStore::new("http://10.0.0.5:4095", tls.clone()),
            Err(StorageError::InsecureTransport(_))
        ));
        assert!(RemoteMtlsBlobStore::new("http://127.0.0.1:4095", tls.clone()).is_ok());
        assert!(RemoteMtlsBlobStore::new("http://localhost:4095", tls.clone()).is_ok());
        assert!(RemoteMtlsBlobStore::new("http://[::1]:4095", tls.clone()).is_ok());
        assert!(
            RemoteMtlsBlobStore::new_with_insecure_http("http://10.0.0.5:4095", tls.clone())
                .is_ok()
        );
        assert!(RemoteMtlsBlobStore::new("ftp://10.0.0.5:4095", tls.clone()).is_err());
        assert!(
            RemoteMtlsBlobStore::new("https://10.0.0.5:4095", tls).is_err(),
            "https without the three TLS paths fails closed"
        );
    }

    #[test]
    fn loopback_detection_is_strict() {
        assert!(is_loopback_host(Some("127.0.0.1")));
        assert!(is_loopback_host(Some("::1")));
        assert!(is_loopback_host(Some("[::1]")));
        assert!(is_loopback_host(Some("LOCALHOST")));
        assert!(!is_loopback_host(Some("10.0.0.5")));
        assert!(!is_loopback_host(Some("localhost.example")));
        assert!(!is_loopback_host(None));
    }
}
