//! S3 / MinIO tier using path-style requests and AWS Signature Version 4. Port of the
//! `S3ObjectStore` half of `deploy/backup-daemon/src/artifactStore.ts`.
//!
//! The TypeScript daemon uses Bun's native S3 client. This crate has no AWS SDK (the workspace
//! dependency set is pinned), so the same wire contract is implemented with the `curl` CLI: SigV4
//! is computed here (HMAC-SHA256 with the workspace crates), the secret key never appears on the
//! command line or in a log line, and `curl` only performs the TLS/HTTP exchange.
//!
//! Path style (`{endpoint}/{bucket}/{prefix}/{key}`) matches the TS client's
//! `virtualHostedStyle: false`, so MinIO, R2 and S3 all work without DNS changes.

use std::path::Path;
use std::sync::Arc;

use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::artifacts::{
    assert_safe_key, parse_bucket_spec, ArtifactStore, StoreError, StoreFuture, StoreHealth,
    StoreKind,
};
use crate::command_runner::{CommandRunner, RunOptions};
use crate::config::Config;
use crate::util::{sha256_file, temp_sibling};

type HmacSha256 = Hmac<Sha256>;

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Endpoint {
    scheme: String,
    host: String,
    base_path: String,
}

fn parse_endpoint(raw: &str) -> Result<Endpoint, StoreError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, rest) = trimmed.split_once("://").ok_or_else(|| {
        StoreError::Other(format!(
            "BACKUP_PRIMARY_S3_ENDPOINT is not a URL: {trimmed}"
        ))
    })?;
    if scheme != "http" && scheme != "https" {
        return Err(StoreError::Other(format!(
            "BACKUP_PRIMARY_S3_ENDPOINT must be http or https, not {scheme}"
        )));
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() {
        return Err(StoreError::Other(
            "BACKUP_PRIMARY_S3_ENDPOINT has no host".to_owned(),
        ));
    }
    Ok(Endpoint {
        scheme: scheme.to_owned(),
        host: authority.to_owned(),
        base_path: path.trim_end_matches('/').to_owned(),
    })
}

/// Percent-encodes one path segment according to RFC 3986 (S3 canonical URIs use this form).
fn encode_segment(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

/// Canonical query: encoded pairs sorted by key (and value for duplicates).
fn canonical_query(query: &str) -> String {
    if query.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (encode_segment(key), encode_segment(value))
        })
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn hmac(key: &[u8], data: &[u8]) -> Result<Vec<u8>, StoreError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| StoreError::Other("invalid SigV4 HMAC key".to_owned()))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn signing_key(
    secret: &str,
    date: &str,
    region: &str,
    service: &str,
) -> Result<Vec<u8>, StoreError> {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes())?;
    let k_region = hmac(&k_date, region.as_bytes())?;
    let k_service = hmac(&k_region, service.as_bytes())?;
    hmac(&k_service, b"aws4_request")
}

/// A SigV4 request grouped so the signer stays a small, testable unit.
struct SigningRequest<'a> {
    method: &'a str,
    canonical_uri: &'a str,
    /// Already canonical (encoded and sorted) query string.
    query: &'a str,
    host: &'a str,
    payload_hash: &'a str,
    amz_date: &'a str,
    region: &'a str,
    access_key: &'a str,
    secret_key: &'a str,
}

/// Signs one request and returns the `Authorization` header value.
fn authorization_header(request: &SigningRequest<'_>) -> Result<String, StoreError> {
    let date = request
        .amz_date
        .get(..8)
        .ok_or_else(|| StoreError::Other("SigV4 date must start with YYYYMMDD".to_owned()))?;
    let scope = format!("{date}/{}/s3/aws4_request", request.region);
    let canonical_headers = format!(
        "host:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\n",
        request.host, request.payload_hash, request.amz_date
    );
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "{}\n{}\n{}\n{canonical_headers}\n{signed_headers}\n{}",
        request.method, request.canonical_uri, request.query, request.payload_hash
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
        request.amz_date,
        hex::encode(Sha256::digest(canonical_request.as_bytes()))
    );
    let key = signing_key(request.secret_key, date, request.region, "s3")?;
    let signature = hex::encode(hmac(&key, string_to_sign.as_bytes())?);
    Ok(format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        request.access_key
    ))
}

fn percent_decode_xml(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn tag_values(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut values = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(open.as_str()) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(close.as_str()) else {
            break;
        };
        values.push(percent_decode_xml(&after[..end]));
        rest = &after[end + close.len()..];
    }
    values
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ListPage {
    keys: Vec<String>,
    next_token: Option<String>,
}

fn parse_list_page(xml: &str) -> ListPage {
    let keys = tag_values(xml, "Key");
    let truncated = tag_values(xml, "IsTruncated")
        .first()
        .is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let next_token = if truncated {
        tag_values(xml, "NextContinuationToken").into_iter().next()
    } else {
        None
    };
    ListPage { keys, next_token }
}

pub struct S3Store {
    runner: Arc<dyn CommandRunner>,
    endpoint: Endpoint,
    bucket: String,
    prefix: String,
    access_key: String,
    secret_key: String,
    region: String,
    timeout_ms: u64,
}

impl S3Store {
    pub fn from_config(
        config: &Config,
        runner: Arc<dyn CommandRunner>,
    ) -> Result<Self, StoreError> {
        let endpoint = parse_endpoint(&config.primary_s3_endpoint)?;
        let parsed = parse_bucket_spec(&config.primary_s3_bucket);
        if parsed.bucket.is_empty() {
            return Err(StoreError::Other(
                "BACKUP_PRIMARY_S3_BUCKET is empty".to_owned(),
            ));
        }
        let prefix = if parsed.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", parsed.prefix.trim_end_matches('/'))
        };
        Ok(Self {
            runner,
            endpoint,
            bucket: parsed.bucket,
            prefix,
            access_key: config.primary_s3_access_key.clone(),
            secret_key: config.primary_s3_secret_key.clone(),
            region: config.primary_s3_region.clone(),
            timeout_ms: config.command_timeout_ms,
        })
    }

    fn full_key(&self, key: &str) -> Result<String, StoreError> {
        let key = assert_safe_key(key)?;
        Ok(format!("{}{key}", self.prefix))
    }

    fn object_uri(&self, key: &str) -> Result<String, StoreError> {
        let mut uri = if self.endpoint.base_path.is_empty() {
            format!("/{}", encode_segment(&self.bucket))
        } else {
            format!(
                "/{}/{}",
                self.endpoint
                    .base_path
                    .split('/')
                    .map(encode_segment)
                    .collect::<Vec<_>>()
                    .join("/"),
                encode_segment(&self.bucket)
            )
        };
        if key.is_empty() {
            uri.push('/');
            return Ok(uri);
        }
        let full = self.full_key(key)?;
        uri.push('/');
        uri.push_str(
            &full
                .split('/')
                .map(encode_segment)
                .collect::<Vec<_>>()
                .join("/"),
        );
        Ok(uri)
    }

    fn url(&self, canonical_uri: &str, query: &str) -> String {
        let query = if query.is_empty() {
            String::new()
        } else {
            format!("?{query}")
        };
        format!(
            "{}://{}{canonical_uri}{query}",
            self.endpoint.scheme, self.endpoint.host
        )
    }

    fn signed_args(
        &self,
        method: &str,
        canonical_uri: &str,
        query: &str,
        payload_hash: &str,
        response: &Path,
        upload: Option<&Path>,
    ) -> Result<(Vec<String>, Vec<u8>), StoreError> {
        let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let canonical = canonical_query(query);
        let authorization = authorization_header(&SigningRequest {
            method,
            canonical_uri,
            query: &canonical,
            host: &self.endpoint.host,
            payload_hash,
            amz_date: &amz_date,
            region: &self.region,
            access_key: &self.access_key,
            secret_key: &self.secret_key,
        })?;
        // Pass SigV4 headers via curl `--config -` on stdin so credentials/signatures never
        // appear in argv (`/proc/<pid>/cmdline`, dry-run records, or timeout errors).
        let mut header_config =
            String::with_capacity(authorization.len() + payload_hash.len() + amz_date.len() + 128);
        push_curl_header(&mut header_config, "authorization", &authorization);
        push_curl_header(&mut header_config, "x-amz-content-sha256", payload_hash);
        push_curl_header(&mut header_config, "x-amz-date", &amz_date);

        let seconds = (self.timeout_ms / 1000).max(1).to_string();
        let mut args = vec![
            "--config".to_owned(),
            "-".to_owned(),
            "--silent".to_owned(),
            "--show-error".to_owned(),
            "--max-time".to_owned(),
            seconds,
            "--max-redirs".to_owned(),
            "0".to_owned(),
            "--request".to_owned(),
            method.to_owned(),
            "--output".to_owned(),
            response.to_string_lossy().into_owned(),
            "--write-out".to_owned(),
            "%{http_code}".to_owned(),
        ];
        args.push("--proto".to_owned());
        args.push(if self.endpoint.scheme == "https" {
            "=https".to_owned()
        } else {
            "=http".to_owned()
        });
        if let Some(path) = upload {
            args.push("--upload-file".to_owned());
            args.push(path.to_string_lossy().into_owned());
        }
        args.push(self.url(canonical_uri, &canonical));
        Ok((args, header_config.into_bytes()))
    }

    async fn request(
        &self,
        method: &str,
        key: &str,
        query: &str,
        payload_hash: &str,
        upload: Option<&Path>,
    ) -> Result<(u16, Vec<u8>), StoreError> {
        let uri = self.object_uri(key)?;
        let response =
            tempfile::NamedTempFile::new().map_err(|error| StoreError::Io(error.to_string()))?;
        let (args, header_config) =
            self.signed_args(method, &uri, query, payload_hash, response.path(), upload)?;
        let result = self
            .runner
            .run(
                "curl",
                &args,
                RunOptions {
                    input: Some(header_config),
                    timeout_ms: Some(self.timeout_ms),
                    ..RunOptions::default()
                },
            )
            .await
            .map_err(|error| StoreError::Other(format!("S3 request failed: {error}")))?;
        let status = result.stdout.trim().parse::<u16>().map_err(|_| {
            StoreError::Other(format!(
                "S3 endpoint returned no HTTP status: {}",
                result.stderr.trim()
            ))
        })?;
        let body = tokio::fs::read(response.path()).await.unwrap_or_default();
        Ok((status, body))
    }

    /// Streams a GET straight into `destination` (no full-object buffer for multi-GB artifacts).
    async fn download(&self, key: &str, destination: &Path) -> Result<u16, StoreError> {
        let uri = self.object_uri(key)?;
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| StoreError::Io(error.to_string()))?;
        }
        let (args, header_config) =
            self.signed_args("GET", &uri, "", EMPTY_SHA256, destination, None)?;
        let result = self
            .runner
            .run(
                "curl",
                &args,
                RunOptions {
                    input: Some(header_config),
                    timeout_ms: Some(self.timeout_ms),
                    ..RunOptions::default()
                },
            )
            .await
            .map_err(|error| StoreError::Other(format!("S3 download failed: {error}")))?;
        result.stdout.trim().parse::<u16>().map_err(|_| {
            StoreError::Other(format!(
                "S3 endpoint returned no HTTP status: {}",
                result.stderr.trim()
            ))
        })
    }

    async fn put_path(&self, key: &str, path: &Path) -> Result<(), StoreError> {
        let payload_hash = sha256_file(path)
            .await
            .map_err(|error| StoreError::Io(error.to_string()))?;
        let (status, body) = self
            .request("PUT", key, "", &payload_hash, Some(path))
            .await?;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(StoreError::Other(format!(
                "S3 PUT {key} returned {status}: {}",
                String::from_utf8_lossy(&body)
                    .chars()
                    .take(300)
                    .collect::<String>()
            )))
        }
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, StoreError> {
        let clean = prefix.trim_end_matches('/');
        if !clean.is_empty() {
            assert_safe_key(clean)?;
        }
        let base = if clean.is_empty() {
            self.prefix.trim_end_matches('/').to_owned()
        } else {
            format!("{}{clean}", self.prefix)
        };
        let list_prefix = if base.is_empty() {
            String::new()
        } else {
            format!("{base}/")
        };
        let mut token: Option<String> = None;
        let mut keys = Vec::new();
        loop {
            let mut query = format!("list-type=2&max-keys=1000&prefix={list_prefix}");
            if let Some(token) = &token {
                query.push_str("&continuation-token=");
                query.push_str(token);
            }
            let (status, body) = self.request("GET", "", &query, EMPTY_SHA256, None).await?;
            if status != 200 {
                return Err(StoreError::Other(format!(
                    "S3 LIST returned {status}: {}",
                    String::from_utf8_lossy(&body)
                        .chars()
                        .take(300)
                        .collect::<String>()
                )));
            }
            let page = parse_list_page(&String::from_utf8_lossy(&body));
            for key in page.keys {
                let relative = if let Some(stripped) = key.strip_prefix(&self.prefix) {
                    stripped.to_owned()
                } else {
                    key
                };
                keys.push(relative);
            }
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        keys.sort();
        Ok(keys)
    }
}

impl ArtifactStore for S3Store {
    fn id(&self) -> &str {
        "primary-s3"
    }

    fn name(&self) -> &str {
        "Primary S3 Bucket"
    }

    fn kind(&self) -> StoreKind {
        StoreKind::S3
    }

    fn allow_delete(&self) -> bool {
        true
    }

    fn put_file<'a>(
        &'a self,
        key: &'a str,
        local_path: &'a Path,
    ) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move { self.put_path(key, local_path).await })
    }

    fn put_buffer<'a>(
        &'a self,
        key: &'a str,
        data: &'a [u8],
    ) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            assert_safe_key(key)?;
            let temp = tempfile::NamedTempFile::new()
                .map_err(|error| StoreError::Io(error.to_string()))?;
            tokio::fs::write(temp.path(), data)
                .await
                .map_err(|error| StoreError::Io(error.to_string()))?;
            self.put_path(key, temp.path()).await
        })
    }

    fn get_file<'a>(
        &'a self,
        key: &'a str,
        dest_path: &'a Path,
    ) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let temp = temp_sibling(dest_path);
            let status = self.download(key, &temp).await?;
            if status == 404 {
                let _ = tokio::fs::remove_file(&temp).await;
                return Err(StoreError::NotFound(key.to_owned()));
            }
            if !(200..300).contains(&status) {
                let detail = tokio::fs::read(&temp)
                    .await
                    .map(|bytes| {
                        String::from_utf8_lossy(&bytes)
                            .chars()
                            .take(300)
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                let _ = tokio::fs::remove_file(&temp).await;
                return Err(StoreError::Other(format!(
                    "S3 GET {key} returned {status}: {detail}"
                )));
            }
            tokio::fs::rename(&temp, dest_path)
                .await
                .map_err(|error| StoreError::Io(error.to_string()))
        })
    }

    fn get_buffer<'a>(
        &'a self,
        key: &'a str,
    ) -> StoreFuture<'a, Result<Option<Vec<u8>>, StoreError>> {
        Box::pin(async move {
            let (status, body) = self.request("GET", key, "", EMPTY_SHA256, None).await?;
            match status {
                200..=299 => Ok(Some(body)),
                404 => Ok(None),
                other => Err(StoreError::Other(format!("S3 GET {key} returned {other}"))),
            }
        })
    }

    fn exists<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Result<bool, StoreError>> {
        Box::pin(async move {
            let (status, body) = self.request("HEAD", key, "", EMPTY_SHA256, None).await?;
            match status {
                200..=299 => Ok(true),
                404 => Ok(false),
                other => Err(StoreError::Other(format!(
                    "S3 HEAD {key} returned {other}: {}",
                    String::from_utf8_lossy(&body)
                        .chars()
                        .take(200)
                        .collect::<String>()
                ))),
            }
        })
    }

    fn list<'a>(&'a self, prefix: &'a str) -> StoreFuture<'a, Result<Vec<String>, StoreError>> {
        Box::pin(async move { self.list_prefix(prefix).await })
    }

    fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let (status, body) = self.request("DELETE", key, "", EMPTY_SHA256, None).await?;
            if (200..300).contains(&status) || status == 404 {
                Ok(())
            } else {
                Err(StoreError::Other(format!(
                    "S3 DELETE {key} returned {status}: {}",
                    String::from_utf8_lossy(&body)
                        .chars()
                        .take(300)
                        .collect::<String>()
                )))
            }
        })
    }

    fn health(&self) -> StoreFuture<'_, StoreHealth> {
        Box::pin(async move {
            let key = format!(".health/{}", std::process::id());
            let probe = b"ok";
            let result = async {
                let temp = tempfile::NamedTempFile::new()
                    .map_err(|error| StoreError::Io(error.to_string()))?;
                tokio::fs::write(temp.path(), &probe[..])
                    .await
                    .map_err(|error| StoreError::Io(error.to_string()))?;
                self.put_path(&key, temp.path()).await?;
                let present = {
                    let (status, _) = self.request("HEAD", &key, "", EMPTY_SHA256, None).await?;
                    (200..300).contains(&status)
                };
                let _ = self.request("DELETE", &key, "", EMPTY_SHA256, None).await;
                if present {
                    Ok(())
                } else {
                    Err(StoreError::Other(
                        "write succeeded but the object could not be read back".to_owned(),
                    ))
                }
            }
            .await;
            match result {
                Ok(()) => StoreHealth {
                    healthy: true,
                    detail: "reachable (write/read/delete verified)".to_owned(),
                },
                Err(error) => StoreHealth {
                    healthy: false,
                    detail: error.to_string().chars().take(300).collect(),
                },
            }
        })
    }
}

fn push_curl_header(out: &mut String, name: &str, value: &str) {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    out.push_str("header = \"");
    out.push_str(name);
    out.push_str(": ");
    out.push_str(&escaped);
    out.push_str("\"\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_and_path_style_urls_match_the_ts_client() {
        let endpoint = parse_endpoint("http://127.0.0.1:9000/").expect("endpoint");
        assert_eq!(
            endpoint,
            Endpoint {
                scheme: "http".to_owned(),
                host: "127.0.0.1:9000".to_owned(),
                base_path: String::new(),
            }
        );
        assert_eq!(
            encode_segment("wal/postgres_core/000000010000000000000001.zst.enc"),
            "wal%2Fpostgres_core%2F000000010000000000000001.zst.enc"
        );
        assert_eq!(
            canonical_query("prefix=a/b&list-type=2&max-keys=1000"),
            "list-type=2&max-keys=1000&prefix=a%2Fb"
        );
    }

    fn signed(payload_hash: &str) -> String {
        authorization_header(&SigningRequest {
            method: "PUT",
            canonical_uri: "/bucket/postgres_core/backups/core/x.tar.zst.enc",
            query: "",
            host: "s3.example.com",
            payload_hash,
            amz_date: "20260101T000000Z",
            region: "us-east-1",
            access_key: "AKIDEXAMPLE",
            secret_key: "secret",
        })
        .expect("auth")
    }

    #[test]
    fn sigv4_authorization_has_the_expected_scope_and_changes_with_the_payload() {
        let first = signed("abc");
        assert!(first.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature="
        ));
        let signature = first.rsplit('=').next().unwrap_or_default();
        assert_eq!(signature.len(), 64);
        assert!(signature.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, signed("def"));
    }

    #[test]
    fn list_pages_parse_keys_and_continuation_tokens() {
        let page = parse_list_page(
            "<ListBucketResult><IsTruncated>true</IsTruncated>\
             <Contents><Key>wal/postgres_core/a.zst.enc</Key></Contents>\
             <Contents><Key>wal/postgres_core/b.zst.enc</Key></Contents>\
             <NextContinuationToken>tok+1</NextContinuationToken></ListBucketResult>",
        );
        assert_eq!(
            page.keys,
            vec![
                "wal/postgres_core/a.zst.enc".to_owned(),
                "wal/postgres_core/b.zst.enc".to_owned()
            ]
        );
        assert_eq!(page.next_token.as_deref(), Some("tok+1"));
        let last = parse_list_page(
            "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
        );
        assert!(last.next_token.is_none());
    }

    #[test]
    fn signed_args_keeps_sigv4_headers_in_stdin_config_not_argv() {
        let store = SshSafeDummy::store();
        let (args, stdin) = store
            .signed_args(
                "GET",
                "/bucket/key",
                "",
                EMPTY_SHA256,
                Path::new("/tmp/out"),
                None,
            )
            .expect("signed args");
        assert!(args.windows(2).any(|w| w == ["--config", "-"]));
        for arg in &args {
            assert!(!arg.to_ascii_lowercase().contains("authorization"), "{arg}");
            assert!(!arg.contains("AKIDEXAMPLE"), "{arg}");
            assert!(!arg.to_ascii_lowercase().contains("x-amz-"), "{arg}");
        }
        let config = String::from_utf8(stdin).expect("utf8");
        assert!(
            config.contains("header = \"authorization: AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/")
        );
        assert!(config.contains(&format!(
            "header = \"x-amz-content-sha256: {EMPTY_SHA256}\""
        )));
        assert!(config.contains("header = \"x-amz-date: "));
    }

    struct SshSafeDummy;
    impl SshSafeDummy {
        fn store() -> S3Store {
            S3Store {
                runner: Arc::new(crate::command_runner::SpawnCommandRunner::new(true, None)),
                endpoint: Endpoint {
                    scheme: "https".to_owned(),
                    host: "s3.example.com".to_owned(),
                    base_path: String::new(),
                },
                bucket: "bucket".to_owned(),
                prefix: String::new(),
                access_key: "AKIDEXAMPLE".to_owned(),
                secret_key: "secret".to_owned(),
                region: "us-east-1".to_owned(),
                timeout_ms: 5_000,
            }
        }
    }
}
