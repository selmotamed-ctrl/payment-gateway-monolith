//! S3/MinIO read tier for `wal-fetch`.
//!
//! The backup daemon writes its S3 tier with path-style AWS Signature Version 4 requests through
//! the `curl` CLI (`backend-rs/bins/backup-daemon-rs/src/s3_store.rs`). This module implements the
//! read half of that contract for the standalone helper: SigV4 is computed in process with the
//! workspace `hmac`/`sha2` crates, `curl` only performs the TLS/HTTP exchange, and every credential
//! stays out of `argv`, the URL and the log lines.
//!
//! The object key is `<prefix>/<file>` where `<file>` is the plain WAL name PostgreSQL passed as
//! `%f`. The pg-native envelope (`wal/<target>/<file>.zst.enc`) is decrypted by
//! `backup-daemon-rs wal-fetch`, not by this helper.

use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::fetch::{hex_lower, is_safe_wal_name, FetchError, FetchOutcome};

type HmacSha256 = Hmac<Sha256>;

/// SHA-256 of an empty payload (the hash SigV4 uses for a bodyless GET).
pub const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Endpoint the daemon and this helper read (MinIO, S3, R2, ...).
pub const ENV_ENDPOINT: &str = "BACKUP_PRIMARY_S3_ENDPOINT";
/// Access key id.
pub const ENV_ACCESS_KEY: &str = "BACKUP_PRIMARY_S3_ACCESS_KEY";
/// Secret access key.
pub const ENV_SECRET_KEY: &str = "BACKUP_PRIMARY_S3_SECRET_KEY";
/// SigV4 region (MinIO ignores it; AWS and R2 need the bucket's region).
pub const ENV_REGION: &str = "BACKUP_PRIMARY_S3_REGION";
/// Temporary session token, preferred over `AWS_SESSION_TOKEN` exactly like Bun's S3 client.
pub const ENV_SESSION_TOKEN: &str = "S3_SESSION_TOKEN";
/// Temporary session token fallback.
pub const ENV_SESSION_TOKEN_FALLBACK: &str = "AWS_SESSION_TOKEN";
/// `path` (default) or `virtual` addressing.
pub const ENV_ADDRESSING: &str = "WAL_FETCH_S3_ADDRESSING_STYLE";
/// Per-attempt timeout in milliseconds.
pub const ENV_TIMEOUT: &str = "WAL_FETCH_S3_TIMEOUT_MS";
/// Daemon-wide timeout used when `WAL_FETCH_S3_TIMEOUT_MS` is absent.
pub const ENV_COMMAND_TIMEOUT: &str = "BACKUP_COMMAND_TIMEOUT_MS";
/// Total attempts (1-10).
pub const ENV_ATTEMPTS: &str = "WAL_FETCH_S3_ATTEMPTS";
/// Base retry delay in milliseconds (multiplied by the attempt number).
pub const ENV_RETRY_DELAY: &str = "WAL_FETCH_S3_RETRY_DELAY_MS";

const DEFAULT_TIMEOUT_MS: u64 = 30 * 60 * 1000;
const DEFAULT_ATTEMPTS: u32 = 3;
const DEFAULT_RETRY_DELAY_MS: u64 = 200;
const MAX_ERROR_BYTES: u64 = 8 * 1024;

/// How the bucket is addressed in the request URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressingStyle {
    /// `{endpoint}/{bucket}/{key}` (the daemon's `virtualHostedStyle: false`).
    Path,
    /// `{bucket}.{endpoint}/{key}`; requires a DNS-compatible bucket and endpoint.
    Virtual,
}

/// Parsed archive target: `s3://bucket/prefix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Target {
    /// Bucket name from the URL.
    pub bucket: String,
    /// Normalised key prefix (no leading/trailing slash; empty means the bucket root).
    pub prefix: String,
}

impl S3Target {
    /// Parse the part after `s3://`.
    pub fn parse_url(rest: &str) -> Result<Self, FetchError> {
        let (bucket, prefix_raw) = rest.split_once('/').unwrap_or((rest, ""));
        if bucket.is_empty() {
            return Err(config_error(
                "s3:// URL has no bucket (expected s3://bucket/prefix)",
            ));
        }
        if bucket
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
            || bucket
                .chars()
                .any(|character| matches!(character, '?' | '#' | '@' | ':'))
        {
            return Err(config_error("s3:// URL has an invalid bucket name"));
        }
        if prefix_raw
            .chars()
            .any(|character| character.is_control() || matches!(character, '?' | '#'))
        {
            return Err(config_error(
                "s3:// URL has an invalid key prefix (control characters, '?' and '#' are not allowed)",
            ));
        }
        let prefix = prefix_raw
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        Ok(Self {
            bucket: bucket.to_owned(),
            prefix,
        })
    }

    fn key(&self, file: &str) -> String {
        if self.prefix.is_empty() {
            file.to_owned()
        } else {
            format!("{}/{}", self.prefix, file)
        }
    }

    fn display(&self, file: &str) -> String {
        format!("s3://{}/{}", self.bucket, self.key(file))
    }
}

/// Parsed endpoint (`https://host[:port][/base]`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Endpoint {
    scheme: String,
    host: String,
    base_path: String,
}

fn parse_endpoint(raw: &str) -> Result<Endpoint, FetchError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(config_error(format!("{ENV_ENDPOINT} is empty")));
    }
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| config_error(format!("{ENV_ENDPOINT} is not an http(s) URL")))?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(config_error(format!(
            "{ENV_ENDPOINT} must use http or https"
        )));
    }
    if rest.contains('?') || rest.contains('#') {
        return Err(config_error(format!(
            "{ENV_ENDPOINT} must not contain a query or fragment"
        )));
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() {
        return Err(config_error(format!("{ENV_ENDPOINT} has no host")));
    }
    if authority.contains('@') {
        return Err(config_error(format!(
            "{ENV_ENDPOINT} must not embed credentials"
        )));
    }
    if authority
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(config_error(format!("{ENV_ENDPOINT} has an invalid host")));
    }
    Ok(Endpoint {
        scheme,
        host: authority.to_owned(),
        base_path: path.trim_matches('/').to_owned(),
    })
}

/// Resolved S3 read configuration.
#[derive(Clone, PartialEq, Eq)]
pub struct S3Config {
    endpoint: Endpoint,
    region: String,
    access_key: String,
    secret_key: String,
    session_token: Option<String>,
    addressing: AddressingStyle,
    timeout_ms: u64,
    attempts: u32,
    retry_delay_ms: u64,
}

impl fmt::Debug for S3Config {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("S3Config")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("access_key", &"<set>")
            .field("secret_key", &"<redacted>")
            .field(
                "session_token",
                &self.session_token.as_ref().map(|_| "<redacted>"),
            )
            .field("addressing", &self.addressing)
            .field("timeout_ms", &self.timeout_ms)
            .field("attempts", &self.attempts)
            .field("retry_delay_ms", &self.retry_delay_ms)
            .finish()
    }
}

impl S3Config {
    /// Read the daemon's S3 environment.
    pub fn from_env() -> Result<Self, FetchError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    fn from_lookup<F>(lookup: F) -> Result<Self, FetchError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let value = |key: &str| {
            lookup(key)
                .map(|raw| raw.trim().to_owned())
                .filter(|raw| !raw.is_empty())
        };

        let region = value(ENV_REGION).unwrap_or_else(|| "us-east-1".to_owned());
        if !region
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(config_error(format!(
                "{ENV_REGION} is not a SigV4 region name"
            )));
        }
        let endpoint_raw =
            value(ENV_ENDPOINT).unwrap_or_else(|| format!("https://s3.{region}.amazonaws.com"));
        let endpoint = parse_endpoint(&endpoint_raw)?;

        let access_key = value(ENV_ACCESS_KEY).ok_or_else(|| {
            config_error(format!("{ENV_ACCESS_KEY} is required for s3:// targets"))
        })?;
        if !access_key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(config_error(format!(
                "{ENV_ACCESS_KEY} contains unsupported characters"
            )));
        }
        let secret_key = value(ENV_SECRET_KEY).ok_or_else(|| {
            config_error(format!("{ENV_SECRET_KEY} is required for s3:// targets"))
        })?;
        if secret_key.chars().any(char::is_control) {
            return Err(config_error(format!(
                "{ENV_SECRET_KEY} contains control characters"
            )));
        }
        let session_token = value(ENV_SESSION_TOKEN).or_else(|| value(ENV_SESSION_TOKEN_FALLBACK));
        if let Some(token) = &session_token {
            if token.chars().any(char::is_control) {
                return Err(config_error(format!(
                    "{ENV_SESSION_TOKEN} contains control characters"
                )));
            }
        }

        let addressing = match value(ENV_ADDRESSING) {
            None => AddressingStyle::Path,
            Some(raw) => match raw.to_ascii_lowercase().as_str() {
                "path" | "path-style" => AddressingStyle::Path,
                "virtual" | "virtual-hosted" | "virtual-hosted-style" => AddressingStyle::Virtual,
                _ => {
                    return Err(config_error(format!(
                        "{ENV_ADDRESSING} must be path or virtual"
                    )))
                }
            },
        };

        let timeout_ms = match value(ENV_TIMEOUT) {
            Some(raw) => parse_u64(&raw, ENV_TIMEOUT)?,
            None => match value(ENV_COMMAND_TIMEOUT) {
                Some(raw) => parse_u64(&raw, ENV_COMMAND_TIMEOUT)?,
                None => DEFAULT_TIMEOUT_MS,
            },
        }
        .clamp(50, 3_600_000);
        let attempts = match value(ENV_ATTEMPTS) {
            Some(raw) => parse_u32(&raw, ENV_ATTEMPTS)?.clamp(1, 10),
            None => DEFAULT_ATTEMPTS,
        };
        let retry_delay_ms = match value(ENV_RETRY_DELAY) {
            Some(raw) => parse_u64(&raw, ENV_RETRY_DELAY)?.min(10_000),
            None => DEFAULT_RETRY_DELAY_MS,
        };

        Ok(Self {
            endpoint,
            region,
            access_key,
            secret_key,
            session_token,
            addressing,
            timeout_ms,
            attempts,
            retry_delay_ms,
        })
    }
}

fn parse_u64(raw: &str, key: &str) -> Result<u64, FetchError> {
    raw.parse::<u64>()
        .map_err(|_| config_error(format!("{key} must be a whole number")))
}

fn parse_u32(raw: &str, key: &str) -> Result<u32, FetchError> {
    raw.parse::<u32>()
        .map_err(|_| config_error(format!("{key} must be a whole number")))
}

fn config_error(message: impl Into<String>) -> FetchError {
    FetchError::S3Config {
        message: message.into(),
    }
}

/// A signed GET ready for `curl`.
struct SignedRequest {
    url: String,
    authorization: String,
    amz_date: String,
    payload_hash: &'static str,
    session_token: Option<String>,
}

fn build_request(
    config: &S3Config,
    target: &S3Target,
    file: &str,
    amz_date: &str,
) -> Result<SignedRequest, FetchError> {
    let key = target.key(file);
    let (host, canonical_uri) = match config.addressing {
        AddressingStyle::Path => (
            config.endpoint.host.clone(),
            join_uri(&[
                config.endpoint.base_path.as_str(),
                target.bucket.as_str(),
                key.as_str(),
            ]),
        ),
        AddressingStyle::Virtual => {
            if !is_dns_bucket(&target.bucket) {
                return Err(config_error(
                    "virtual-hosted addressing needs a DNS-compatible bucket name",
                ));
            }
            (
                format!("{}.{}", target.bucket, config.endpoint.host),
                join_uri(&[config.endpoint.base_path.as_str(), key.as_str()]),
            )
        }
    };
    let authorization = authorization_header(&SigningInput {
        method: "GET",
        canonical_uri: &canonical_uri,
        query: "",
        host: &host,
        payload_hash: EMPTY_SHA256,
        amz_date,
        region: &config.region,
        access_key: &config.access_key,
        secret_key: &config.secret_key,
        session_token: config.session_token.as_deref(),
    })?;
    let url = format!("{}://{}{canonical_uri}", config.endpoint.scheme, host);
    Ok(SignedRequest {
        url,
        authorization,
        amz_date: amz_date.to_owned(),
        payload_hash: EMPTY_SHA256,
        session_token: config.session_token.clone(),
    })
}

fn is_dns_bucket(bucket: &str) -> bool {
    !bucket.is_empty()
        && bucket.len() <= 63
        && bucket.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'.')
        })
        && !bucket.starts_with('-')
        && !bucket.ends_with('-')
        && !bucket.starts_with('.')
        && !bucket.ends_with('.')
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

fn join_uri(segments: &[&str]) -> String {
    let encoded: Vec<String> = segments
        .iter()
        .flat_map(|segment| segment.split('/'))
        .filter(|part| !part.is_empty())
        .map(encode_segment)
        .collect();
    format!("/{}", encoded.join("/"))
}

/// A SigV4 request grouped so the signer stays a small, testable unit.
struct SigningInput<'a> {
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
    session_token: Option<&'a str>,
}

fn authorization_header(request: &SigningInput<'_>) -> Result<String, FetchError> {
    let date = request
        .amz_date
        .get(..8)
        .ok_or_else(|| config_error("SigV4 date must start with YYYYMMDD"))?;
    let scope = format!("{date}/{}/s3/aws4_request", request.region);
    let mut canonical_headers = format!(
        "host:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\n",
        request.host, request.payload_hash, request.amz_date
    );
    let mut signed_headers = "host;x-amz-content-sha256;x-amz-date".to_owned();
    if let Some(token) = request.session_token {
        canonical_headers.push_str(&format!("x-amz-security-token:{token}\n"));
        signed_headers.push_str(";x-amz-security-token");
    }
    let canonical_request = format!(
        "{}\n{}\n{}\n{canonical_headers}\n{signed_headers}\n{}",
        request.method, request.canonical_uri, request.query, request.payload_hash
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
        request.amz_date,
        hex_lower(&Sha256::digest(canonical_request.as_bytes()))
    );
    let key = signing_key(request.secret_key, date, request.region, "s3")?;
    let signature = hex_lower(&hmac_sha256(&key, string_to_sign.as_bytes())?);
    Ok(format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        request.access_key
    ))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Result<Vec<u8>, FetchError> {
    let mut mac =
        HmacSha256::new_from_slice(key).map_err(|_| config_error("invalid SigV4 HMAC key"))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn signing_key(
    secret: &str,
    date: &str,
    region: &str,
    service: &str,
) -> Result<Vec<u8>, FetchError> {
    let k_date = hmac_sha256(format!("AWS4{secret}").as_bytes(), date.as_bytes())?;
    let k_region = hmac_sha256(&k_date, region.as_bytes())?;
    let k_service = hmac_sha256(&k_region, service.as_bytes())?;
    hmac_sha256(&k_service, b"aws4_request")
}

/// Fetch `<prefix>/<file>` to `destination` through a temporary sibling and an atomic rename.
pub fn fetch_s3(
    config: &S3Config,
    target: &S3Target,
    file: &str,
    destination: &Path,
) -> Result<FetchOutcome, FetchError> {
    if !is_safe_wal_name(file) {
        return Err(FetchError::UnsafeName {
            file: file.to_owned(),
        });
    }
    let mut last_error: Option<FetchError> = None;
    for attempt in 1..=config.attempts {
        let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let request = build_request(config, target, file, &amz_date)?;
        let temp = temp_path(destination, attempt);
        create_temp(&temp)?;
        let result = run_curl(config, &request, &temp).and_then(|status| {
            if (200..=299).contains(&status) {
                finish_download(&temp, destination, file)
            } else {
                let error = status_error(status, &temp, target, file);
                let _ = std::fs::remove_file(&temp);
                Err(error)
            }
        });
        match result {
            Ok(outcome) => return Ok(outcome),
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                if !error.is_retryable() || attempt == config.attempts {
                    return Err(error);
                }
                last_error = Some(error);
                if config.retry_delay_ms > 0 {
                    std::thread::sleep(Duration::from_millis(
                        config.retry_delay_ms.saturating_mul(u64::from(attempt)),
                    ));
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| FetchError::S3Transport {
        message: "S3 request failed".to_owned(),
    }))
}

fn run_curl(config: &S3Config, request: &SignedRequest, output: &Path) -> Result<u16, FetchError> {
    let mut command = Command::new("curl");
    command
        .arg("--config")
        .arg("-")
        .arg("--silent")
        .arg("--show-error")
        .arg("--max-time")
        .arg(format_seconds(config.timeout_ms))
        .arg("--max-redirs")
        .arg("0")
        .arg("--request")
        .arg("GET")
        .arg("--output")
        .arg(output)
        .arg("--write-out")
        .arg("%{http_code}")
        .arg("--proto")
        .arg(format!("={}", config.endpoint.scheme));
    if is_loopback(&config.endpoint.host) {
        command.arg("--noproxy").arg("*");
    }
    command.arg(request.url.as_str());
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            config_error("curl is required for s3:// targets")
        } else {
            FetchError::S3Transport {
                message: format!("could not start curl: {error}"),
            }
        }
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(error) = stdin.write_all(header_config(request).as_bytes()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(FetchError::S3Transport {
                message: format!("could not send request headers to curl: {error}"),
            });
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| FetchError::S3Transport {
            message: format!("could not read curl output: {error}"),
        })?;
    if output.status.code() != Some(0) {
        let code = output
            .status
            .code()
            .map_or_else(|| "signal".to_owned(), |value| value.to_string());
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = redact(
            stderr.as_ref(),
            &[
                config.secret_key.as_str(),
                config.session_token.as_deref().unwrap_or(""),
            ],
        );
        let detail = if message.is_empty() {
            String::new()
        } else {
            format!(": {message}")
        };
        return Err(FetchError::S3Transport {
            message: format!("curl exited with {code}{detail}"),
        });
    }
    let status_text = String::from_utf8_lossy(&output.stdout);
    let status = status_text
        .trim()
        .parse::<u16>()
        .map_err(|_| FetchError::S3Transport {
            message: "curl returned no HTTP status".to_owned(),
        })?;
    if status < 100 {
        return Err(FetchError::S3Transport {
            message: format!("curl returned an invalid HTTP status: {status}"),
        });
    }
    Ok(status)
}

fn header_config(request: &SignedRequest) -> String {
    let mut config = String::new();
    push_header(&mut config, "authorization", &request.authorization);
    push_header(&mut config, "x-amz-content-sha256", request.payload_hash);
    push_header(&mut config, "x-amz-date", &request.amz_date);
    if let Some(token) = &request.session_token {
        push_header(&mut config, "x-amz-security-token", token);
    }
    config
}

fn push_header(out: &mut String, name: &str, value: &str) {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    out.push_str(&format!("header = \"{name}: {escaped}\"\n"));
}

fn format_seconds(milliseconds: u64) -> String {
    format!("{}.{:03}", milliseconds / 1000, milliseconds % 1000)
}

fn is_loopback(host: &str) -> bool {
    if host.starts_with('[') {
        return host.starts_with("[::1]");
    }
    let name = host.split(':').next().unwrap_or(host);
    name == "localhost" || name == "127.0.0.1" || name.starts_with("127.")
}

fn temp_path(destination: &Path, attempt: u32) -> PathBuf {
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    let name = destination
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "segment".to_owned());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    parent.join(format!(
        ".{name}.wal-fetch-{}-{nanos}-s3-{attempt}",
        std::process::id()
    ))
}

fn create_temp(path: &Path) -> Result<(), FetchError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map(|_| ())
        .map_err(|source| FetchError::Io {
            path: path.to_path_buf(),
            source,
        })
}

fn finish_download(
    temp: &Path,
    destination: &Path,
    file: &str,
) -> Result<FetchOutcome, FetchError> {
    let (bytes, sha256) = finalize_temp(temp, destination)?;
    Ok(FetchOutcome {
        file: file.to_owned(),
        destination: destination.to_path_buf(),
        bytes,
        sha256,
    })
}

fn finalize_temp(temp: &Path, destination: &Path) -> Result<(u64, String), FetchError> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(temp)
        .map_err(|source| FetchError::Io {
            path: temp.to_path_buf(),
            source,
        })?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer).map_err(|source| FetchError::Io {
            path: temp.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    file.sync_all().map_err(|source| FetchError::Io {
        path: temp.to_path_buf(),
        source,
    })?;
    drop(file);
    if let Err(source) = std::fs::rename(temp, destination) {
        let _ = std::fs::remove_file(temp);
        return Err(FetchError::Io {
            path: destination.to_path_buf(),
            source,
        });
    }
    Ok((total, hex_lower(&hasher.finalize())))
}

fn status_error(status: u16, temp: &Path, target: &S3Target, file: &str) -> FetchError {
    let code = error_code(temp).unwrap_or_default();
    match status {
        404 if code == "NoSuchBucket" => {
            config_error(format!("S3 bucket '{}' does not exist", target.bucket))
        }
        404 => FetchError::S3NotFound {
            key: target.display(file),
        },
        401 | 403 => FetchError::S3Auth { status, code },
        _ => FetchError::S3Status { status, code },
    }
}

fn error_code(temp: &Path) -> Option<String> {
    let file = std::fs::File::open(temp).ok()?;
    let mut bytes = Vec::new();
    let _ = file.take(MAX_ERROR_BYTES).read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let start = text.find("<Code>")? + "<Code>".len();
    let end = text.get(start..)?.find("</Code>")? + start;
    let code = text.get(start..end)?.trim();
    if code.is_empty()
        || code.len() > 64
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    {
        return None;
    }
    Some(code.to_owned())
}

fn redact(message: &str, secrets: &[&str]) -> String {
    let mut redacted = message.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            redacted = redacted.replace(secret, "[REDACTED]");
        }
    }
    redacted
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use crate::fetch::FetchError;

    use super::*;

    const TEST_SECRET: &str = "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY";

    fn temp_dir(label: &str) -> PathBuf {
        let unique = format!(
            "wal-fetch-s3-{}-{}-{label}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn curl_available() -> bool {
        Command::new("curl")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
    }

    fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    fn example_config() -> S3Config {
        S3Config {
            endpoint: parse_endpoint("https://s3.example.com").expect("endpoint"),
            region: "us-east-1".to_owned(),
            access_key: "AKIDEXAMPLE".to_owned(),
            secret_key: "secret".to_owned(),
            session_token: None,
            addressing: AddressingStyle::Path,
            timeout_ms: 30_000,
            attempts: 1,
            retry_delay_ms: 0,
        }
    }

    fn fake_config(
        server: &FakeS3,
        attempts: u32,
        timeout_ms: u64,
        token: Option<&str>,
    ) -> S3Config {
        S3Config {
            endpoint: parse_endpoint(&server.url()).expect("endpoint"),
            region: "us-east-1".to_owned(),
            access_key: "AKIDEXAMPLE".to_owned(),
            secret_key: TEST_SECRET.to_owned(),
            session_token: token.map(str::to_owned),
            addressing: AddressingStyle::Path,
            timeout_ms,
            attempts,
            retry_delay_ms: 0,
        }
    }

    #[test]
    fn s3_urls_are_parsed_and_normalised() {
        assert_eq!(
            S3Target::parse_url("pg-backups").expect("bucket"),
            S3Target {
                bucket: "pg-backups".to_owned(),
                prefix: String::new(),
            }
        );
        assert_eq!(
            S3Target::parse_url("pg-backups/prod//wal/").expect("prefix"),
            S3Target {
                bucket: "pg-backups".to_owned(),
                prefix: "prod/wal".to_owned(),
            }
        );
        assert_eq!(
            S3Target::parse_url("pg-backups//").expect("empty prefix"),
            S3Target {
                bucket: "pg-backups".to_owned(),
                prefix: String::new(),
            }
        );
        for bad in [
            "",
            "/wal",
            "bucket/a?b",
            "bucket/a#b",
            "bad bucket/wal",
            "bucket/name\u{7f}",
            "bucket@host/wal",
        ] {
            let error = S3Target::parse_url(bad).expect_err(bad);
            assert_eq!(
                error.exit_code(),
                crate::fetch::EXIT_CONFIG,
                "{bad}: {error}"
            );
        }
    }

    #[test]
    fn endpoints_are_validated() {
        let endpoint = parse_endpoint("http://127.0.0.1:9000/minio/").expect("endpoint");
        assert_eq!(endpoint.scheme, "http");
        assert_eq!(endpoint.host, "127.0.0.1:9000");
        assert_eq!(endpoint.base_path, "minio");
        for bad in [
            "",
            "s3.example.com",
            "ftp://s3.example.com",
            "https://user:pass@s3.example.com",
            "https://s3.example.com?x=1",
            "https:///bucket",
        ] {
            let error = parse_endpoint(bad).expect_err(bad);
            assert_eq!(
                error.exit_code(),
                crate::fetch::EXIT_CONFIG,
                "{bad}: {error}"
            );
        }
    }

    #[test]
    fn configuration_defaults_to_aws_regional_endpoint() {
        let config = S3Config::from_lookup(lookup(&[
            (ENV_ACCESS_KEY, "AKIDEXAMPLE"),
            (ENV_SECRET_KEY, "secret"),
            (ENV_REGION, "eu-central-1"),
        ]))
        .expect("config");
        assert_eq!(config.endpoint.scheme, "https");
        assert_eq!(config.endpoint.host, "s3.eu-central-1.amazonaws.com");
        assert_eq!(config.endpoint.base_path, "");
        assert_eq!(config.addressing, AddressingStyle::Path);
        assert_eq!(config.timeout_ms, DEFAULT_TIMEOUT_MS);
        assert_eq!(config.attempts, DEFAULT_ATTEMPTS);
        assert_eq!(config.retry_delay_ms, DEFAULT_RETRY_DELAY_MS);
        assert!(config.session_token.is_none());
    }

    #[test]
    fn configuration_reads_the_daemon_and_minio_keys() {
        let config = S3Config::from_lookup(lookup(&[
            (ENV_ENDPOINT, "http://127.0.0.1:9000/minio/"),
            (ENV_ACCESS_KEY, "minioadmin"),
            (ENV_SECRET_KEY, "minioadmin"),
            (ENV_SESSION_TOKEN, "token-value"),
            (ENV_ADDRESSING, "virtual"),
            (ENV_TIMEOUT, "1500"),
            (ENV_ATTEMPTS, "9"),
            (ENV_RETRY_DELAY, "0"),
        ]))
        .expect("config");
        assert_eq!(config.endpoint.base_path, "minio");
        assert_eq!(config.addressing, AddressingStyle::Virtual);
        assert_eq!(config.timeout_ms, 1500);
        assert_eq!(config.attempts, 9);
        assert_eq!(config.retry_delay_ms, 0);
        assert_eq!(config.session_token.as_deref(), Some("token-value"));
        let debug = format!("{config:?}");
        assert!(!debug.contains("minioadmin"), "{debug}");
        assert!(!debug.contains("token-value"), "{debug}");
    }

    #[test]
    fn configuration_falls_back_to_the_daemon_timeout_and_session_token() {
        let config = S3Config::from_lookup(lookup(&[
            (ENV_ACCESS_KEY, "AKIDEXAMPLE"),
            (ENV_SECRET_KEY, "secret"),
            (ENV_COMMAND_TIMEOUT, "45000"),
            (ENV_SESSION_TOKEN_FALLBACK, "aws-token"),
            (ENV_ATTEMPTS, "99"),
        ]))
        .expect("config");
        assert_eq!(config.timeout_ms, 45_000);
        assert_eq!(config.attempts, 10);
        assert_eq!(config.session_token.as_deref(), Some("aws-token"));
    }

    #[test]
    fn configuration_errors_name_the_key_but_never_the_value() {
        let error =
            S3Config::from_lookup(lookup(&[(ENV_ACCESS_KEY, "AKIDEXAMPLE")])).expect_err("secret");
        assert_eq!(error.exit_code(), crate::fetch::EXIT_CONFIG);
        assert!(error.to_string().contains(ENV_SECRET_KEY), "{error}");

        let error = S3Config::from_lookup(lookup(&[
            (ENV_ACCESS_KEY, "AKIDEXAMPLE"),
            (ENV_SECRET_KEY, "secret"),
            (ENV_TIMEOUT, "soon"),
        ]))
        .expect_err("timeout");
        assert!(error.to_string().contains(ENV_TIMEOUT), "{error}");
        assert!(!error.to_string().contains("secret"), "{error}");

        let error = S3Config::from_lookup(lookup(&[
            (ENV_ACCESS_KEY, "AKIDEXAMPLE"),
            (ENV_SECRET_KEY, "secret"),
            (ENV_ADDRESSING, "weird"),
        ]))
        .expect_err("addressing");
        assert!(error.to_string().contains(ENV_ADDRESSING), "{error}");
    }

    #[test]
    fn sigv4_matches_an_independent_known_answer() {
        let signed = |payload: &str, token: Option<&str>| {
            authorization_header(&SigningInput {
                method: "GET",
                canonical_uri: "/bucket/prefix/000000010000000000000001",
                query: "",
                host: "s3.example.com",
                payload_hash: payload,
                amz_date: "20260101T000000Z",
                region: "us-east-1",
                access_key: "AKIDEXAMPLE",
                secret_key: "secret",
                session_token: token,
            })
            .expect("authorization")
        };
        assert_eq!(
            signed(EMPTY_SHA256, None),
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-content-sha256;x-amz-date, \
             Signature=d09e0b5d9a86ee8f93c504cdc44b4f0735374bb8209e5edea17463520945497c"
        );
        assert_eq!(
            signed(EMPTY_SHA256, Some("tok/en+=")),
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-content-sha256;x-amz-date;x-amz-security-token, \
             Signature=c78aa9ae11e10377e6c4e850dc0c3244763c900f01b2aeff4fadf28efa6c5fc3"
        );
        assert_ne!(signed("abc", None), signed(EMPTY_SHA256, None));
    }

    #[test]
    fn path_and_virtual_addressing_build_the_expected_urls() {
        let mut config = example_config();
        let target = S3Target::parse_url("bucket/prod/wal").expect("target");
        let request = build_request(
            &config,
            &target,
            "000000010000000000000001",
            "20260101T000000Z",
        )
        .expect("path request");
        assert_eq!(
            request.url,
            "https://s3.example.com/bucket/prod/wal/000000010000000000000001"
        );

        config.addressing = AddressingStyle::Virtual;
        let request = build_request(
            &config,
            &target,
            "000000010000000000000001",
            "20260101T000000Z",
        )
        .expect("virtual request");
        assert_eq!(
            request.url,
            "https://bucket.s3.example.com/prod/wal/000000010000000000000001"
        );

        config.endpoint = parse_endpoint("http://127.0.0.1:9000/minio/").expect("endpoint");
        config.addressing = AddressingStyle::Path;
        let request = build_request(
            &config,
            &target,
            "000000010000000000000001",
            "20260101T000000Z",
        )
        .expect("base path request");
        assert_eq!(
            request.url,
            "http://127.0.0.1:9000/minio/bucket/prod/wal/000000010000000000000001"
        );
    }

    #[test]
    fn keys_are_percent_encoded_per_segment() {
        assert_eq!(encode_segment("a b"), "a%20b");
        assert_eq!(encode_segment("a+b/c"), "a%2Bb%2Fc");
        assert_eq!(
            join_uri(&["", "bucket", "prod wal/00000001"]),
            "/bucket/prod%20wal/00000001"
        );
    }

    #[test]
    fn session_tokens_are_sent_and_signed() {
        let mut config = example_config();
        config.session_token = Some("tok/en+=".to_owned());
        let target = S3Target::parse_url("bucket/prefix").expect("target");
        let request = build_request(
            &config,
            &target,
            "000000010000000000000001",
            "20260101T000000Z",
        )
        .expect("request");
        let headers = header_config(&request);
        assert!(
            headers.contains("x-amz-security-token: tok/en+="),
            "{headers}"
        );
        assert!(
            request.authorization.contains("x-amz-security-token"),
            "{}",
            request.authorization
        );
        assert!(
            request.authorization.contains(
                "Signature=c78aa9ae11e10377e6c4e850dc0c3244763c900f01b2aeff4fadf28efa6c5fc3"
            ),
            "{}",
            request.authorization
        );
    }

    #[test]
    fn a_200_download_writes_the_object_atomically_and_signs_the_request() {
        if !curl_available() {
            eprintln!("skipping: curl is not installed");
            return;
        }
        let body: Vec<u8> = (0..4096).map(|index| (index % 251) as u8).collect();
        let server = FakeS3::start(vec![FakeResponse::ok(body.clone())]);
        let config = fake_config(&server, 1, 5_000, None);
        let target = S3Target::parse_url("bucket/prod/wal").expect("target");
        let dir = temp_dir("200");
        let destination = dir.join("000000010000000000000001");

        let outcome =
            fetch_s3(&config, &target, "000000010000000000000001", &destination).expect("fetched");
        assert_eq!(outcome.bytes, body.len() as u64);
        assert_eq!(outcome.sha256, crate::fetch::sha256_hex(&body));
        assert_eq!(std::fs::read(&destination).expect("read"), body);

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert!(
            request.starts_with("GET /bucket/prod/wal/000000010000000000000001 HTTP/1.1\r\n"),
            "{request}"
        );
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("authorization: aws4-hmac-sha256 credential=akidexample/"),
            "{request}"
        );
        assert!(
            lower.contains("signedheaders=host;x-amz-content-sha256;x-amz-date"),
            "{request}"
        );
        let payload_header = format!("x-amz-content-sha256: {EMPTY_SHA256}");
        assert!(lower.contains(payload_header.as_str()), "{request}");
        assert!(lower.contains("x-amz-date: "), "{request}");
        let host_header = format!("host: {}", server.address);
        assert!(lower.contains(host_header.as_str()), "{request}");
        assert!(!request.contains(TEST_SECRET), "{request}");

        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("wal-fetch"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_404_is_reported_as_not_found_and_leaves_no_file() {
        if !curl_available() {
            eprintln!("skipping: curl is not installed");
            return;
        }
        let server = FakeS3::start(vec![FakeResponse::status(
            404,
            b"<Error><Code>NoSuchKey</Code><Message>missing</Message></Error>".to_vec(),
        )]);
        let config = fake_config(&server, 1, 5_000, None);
        let target = S3Target::parse_url("bucket/prefix").expect("target");
        let dir = temp_dir("404");
        let destination = dir.join("000000010000000000000001");

        let error = fetch_s3(&config, &target, "000000010000000000000001", &destination)
            .expect_err("missing");
        assert!(matches!(&error, FetchError::S3NotFound { .. }), "{error}");
        assert_eq!(error.exit_code(), crate::fetch::EXIT_PRECONDITION);
        assert!(!destination.exists());
        assert!(!error.to_string().contains(TEST_SECRET));
    }

    #[test]
    fn a_403_is_an_auth_error_with_a_redacted_message() {
        if !curl_available() {
            eprintln!("skipping: curl is not installed");
            return;
        }
        let server = FakeS3::start(vec![FakeResponse::status(
            403,
            b"<Error><Code>AccessDenied</Code><Message>denied</Message></Error>".to_vec(),
        )]);
        let config = fake_config(&server, 1, 5_000, None);
        let target = S3Target::parse_url("bucket/prefix").expect("target");
        let dir = temp_dir("403");
        let destination = dir.join("000000010000000000000001");

        let error = fetch_s3(&config, &target, "000000010000000000000001", &destination)
            .expect_err("denied");
        assert!(
            matches!(&error, FetchError::S3Auth { status, .. } if *status == 403),
            "{error}"
        );
        assert_eq!(error.exit_code(), crate::fetch::EXIT_TRANSPORT);
        assert!(error.to_string().contains("AccessDenied"), "{error}");
        assert!(!error.to_string().contains(TEST_SECRET), "{error}");
        assert!(!destination.exists());
    }

    #[test]
    fn a_timeout_is_a_transport_error() {
        if !curl_available() {
            eprintln!("skipping: curl is not installed");
            return;
        }
        let server = FakeS3::start(vec![FakeResponse::delay(Duration::from_millis(750))]);
        let config = fake_config(&server, 1, 250, None);
        let target = S3Target::parse_url("bucket/prefix").expect("target");
        let dir = temp_dir("timeout");
        let destination = dir.join("000000010000000000000001");

        let error = fetch_s3(&config, &target, "000000010000000000000001", &destination)
            .expect_err("timeout");
        assert!(matches!(&error, FetchError::S3Transport { .. }), "{error}");
        assert_eq!(error.exit_code(), crate::fetch::EXIT_TRANSPORT);
        assert!(!error.to_string().contains(TEST_SECRET));
        assert!(!destination.exists());
    }

    #[test]
    fn transient_statuses_are_retried_and_a_later_200_wins() {
        if !curl_available() {
            eprintln!("skipping: curl is not installed");
            return;
        }
        let server = FakeS3::start(vec![
            FakeResponse::status(503, b"busy".to_vec()),
            FakeResponse::ok(b"segment".to_vec()),
        ]);
        let config = fake_config(&server, 2, 5_000, None);
        let target = S3Target::parse_url("bucket/prefix").expect("target");
        let dir = temp_dir("retry");
        let destination = dir.join("000000010000000000000001");

        let outcome =
            fetch_s3(&config, &target, "000000010000000000000001", &destination).expect("retried");
        assert_eq!(outcome.bytes, 7);
        assert_eq!(std::fs::read(&destination).expect("read"), b"segment");
        assert_eq!(server.requests().len(), 2);
    }

    #[test]
    fn unsafe_names_never_reach_the_network() {
        let server = FakeS3::start(vec![]);
        let config = fake_config(&server, 1, 5_000, None);
        let target = S3Target::parse_url("bucket/prefix").expect("target");
        let dir = temp_dir("unsafe");
        let error = fetch_s3(&config, &target, "../../etc/passwd", &dir.join("segment"))
            .expect_err("unsafe");
        assert!(matches!(&error, FetchError::UnsafeName { .. }));
        assert_eq!(error.exit_code(), crate::fetch::EXIT_FAILURE);
        assert!(server.requests().is_empty());
    }

    struct FakeResponse {
        status: u16,
        body: Vec<u8>,
        delay: Option<Duration>,
        respond: bool,
    }

    impl FakeResponse {
        fn ok(body: Vec<u8>) -> Self {
            Self {
                status: 200,
                body,
                delay: None,
                respond: true,
            }
        }

        fn status(status: u16, body: Vec<u8>) -> Self {
            Self {
                status,
                body,
                delay: None,
                respond: true,
            }
        }

        fn delay(delay: Duration) -> Self {
            Self {
                status: 200,
                body: Vec::new(),
                delay: Some(delay),
                respond: false,
            }
        }
    }

    struct FakeS3 {
        address: std::net::SocketAddr,
        requests: Arc<Mutex<Vec<String>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl FakeS3 {
        fn start(responses: Vec<FakeResponse>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.set_nonblocking(true).expect("nonblocking");
            let address = listener.local_addr().expect("address");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&requests);
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                let mut index = 0usize;
                while index < responses.len() && !flag.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let request = read_request(&mut stream);
                            captured.lock().expect("requests").push(request);
                            let response = &responses[index];
                            if let Some(delay) = response.delay {
                                thread::sleep(delay);
                            }
                            if response.respond {
                                let head = format!(
                                    "HTTP/1.1 {} Fake\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    response.status,
                                    response.body.len()
                                );
                                let _ = stream.write_all(head.as_bytes());
                                let _ = stream.write_all(&response.body);
                                let _ = stream.flush();
                            }
                            let _ = stream.shutdown(Shutdown::Both);
                            index += 1;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                address,
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn url(&self) -> String {
            format!("http://{}", self.address)
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().expect("requests").clone()
        }
    }

    impl Drop for FakeS3 {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn read_request(stream: &mut TcpStream) -> String {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    buffer.extend_from_slice(&chunk[..read]);
                    if buffer
                        .windows(4)
                        .any(|window| window == b"\r\n\r\n".as_slice())
                        || buffer.len() > 16 * 1024
                    {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buffer).into_owned()
    }
}
