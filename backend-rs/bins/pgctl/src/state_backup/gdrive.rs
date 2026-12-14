//! Native Rust Google Drive API v3 client (`reqwest` + `rustls` + `jsonwebtoken`).
//!
//! Supports both:
//! - Google Cloud Service Account JSON (`RS256` JWT assertion exchange), and
//! - OAuth 2.0 Client ID + Client Secret + Refresh Token (personal Google Drive).

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::Duration;

use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use pg_deploy_config::{lookup_secret, GdriveAuthMode, GdriveBackupConfig};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::secrets::SecretMap;
use crate::util;

const DEFAULT_OAUTH_BASE: &str = "https://oauth2.googleapis.com";
const DEFAULT_API_BASE: &str = "https://www.googleapis.com";
const MAX_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveFileInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(rename = "sha256Checksum", default)]
    pub sha256_checksum: Option<String>,
    #[serde(rename = "createdTime", default)]
    pub created_time: Option<String>,
    #[serde(rename = "appProperties", default)]
    pub app_properties: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Clone)]
pub enum GdriveAuth {
    ServiceAccount {
        client_email: String,
        private_key_pem: Zeroizing<String>,
        token_uri: String,
    },
    OauthRefreshToken {
        client_id: String,
        client_secret: SecretString,
        refresh_token: SecretString,
    },
}

#[derive(Debug, Deserialize)]
struct ServiceAccountFile {
    #[serde(rename = "type")]
    account_type: String,
    client_email: String,
    private_key: String,
    #[serde(default)]
    token_uri: Option<String>,
}

#[derive(Debug, Serialize)]
struct ServiceAccountClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: u64,
    exp: u64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct FolderMetadata {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "mimeType", default)]
    mime_type: String,
    #[serde(default)]
    trashed: bool,
    #[serde(default)]
    capabilities: Option<FolderCapabilities>,
}

#[derive(Debug, Deserialize)]
struct FolderCapabilities {
    #[serde(rename = "canAddChildren", default)]
    can_add_children: bool,
}

#[derive(Debug, Deserialize)]
struct FileListResponse {
    #[serde(default)]
    files: Vec<DriveFileInfo>,
}

pub struct GdriveClient {
    http: reqwest::Client,
    auth: GdriveAuth,
    oauth_base: String,
    api_base: String,
}

impl GdriveClient {
    /// Build a client from `[state_backup.gdrive]` and resolved secrets.
    pub fn from_config(cfg: &GdriveBackupConfig, secrets: &SecretMap) -> Result<Self, String> {
        let sa_auth = resolve_service_account(cfg, secrets)?;
        let oauth_auth = resolve_oauth_refresh(cfg, secrets);

        let auth = match cfg.auth_mode {
            GdriveAuthMode::ServiceAccount => sa_auth.ok_or_else(|| {
                crate::agent_guard::format_input_required(
                    "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                    "state_backup.gdrive",
                    "Service Account JSON path or secret is missing",
                    "DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH in deploy.env",
                )
            })?,
            GdriveAuthMode::OauthRefreshToken => oauth_auth?,
            GdriveAuthMode::Auto => {
                if let Some(sa) = sa_auth {
                    sa
                } else {
                    oauth_auth?
                }
            }
        };

        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| format!("build Google Drive HTTP client: {e}"))?;

        let (oauth_base, api_base) = match cfg
            .endpoint_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(base) => {
                let clean = base.trim_end_matches('/').to_owned();
                (clean.clone(), clean)
            }
            None => (DEFAULT_OAUTH_BASE.to_owned(), DEFAULT_API_BASE.to_owned()),
        };

        Ok(Self {
            http,
            auth,
            oauth_base,
            api_base,
        })
    }

    pub async fn access_token(&self) -> Result<Zeroizing<String>, String> {
        match &self.auth {
            GdriveAuth::ServiceAccount {
                client_email,
                private_key_pem,
                token_uri,
            } => {
                let aud = if self.oauth_base != DEFAULT_OAUTH_BASE {
                    format!("{}/token", self.oauth_base)
                } else {
                    token_uri.clone()
                };
                let now = util::now_unix();
                let claims = ServiceAccountClaims {
                    iss: client_email,
                    scope: "https://www.googleapis.com/auth/drive",
                    aud: &aud,
                    iat: now,
                    exp: now + 300,
                };
                let key = EncodingKey::from_rsa_pem(private_key_pem.as_bytes())
                    .map_err(|e| format!("parse Google Service Account RSA private key: {e}"))?;
                let jwt = encode(&Header::new(Algorithm::RS256), &claims, &key)
                    .map_err(|e| format!("sign Service Account JWT: {e}"))?;
                let form_body = url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(&[
                        ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                        ("assertion", jwt.as_str()),
                    ])
                    .finish();
                let resp = self
                    .http
                    .post(&aud)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(form_body)
                    .send()
                    .await
                    .map_err(|e| format!("Google OAuth token request failed: {e}"))?;
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if !status.is_success() {
                    return Err(format!(
                        "Google Service Account token exchange failed (HTTP {status}): {}",
                        crate::redact::redact_line(&body)
                    ));
                }
                let parsed: TokenResponse = serde_json::from_str(&body)
                    .map_err(|e| format!("parse Google OAuth token response: {e}"))?;
                Ok(Zeroizing::new(parsed.access_token))
            }
            GdriveAuth::OauthRefreshToken {
                client_id,
                client_secret,
                refresh_token,
            } => {
                let url = format!("{}/token", self.oauth_base);
                let form_body = url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(&[
                        ("grant_type", "refresh_token"),
                        ("client_id", client_id.as_str()),
                        ("client_secret", client_secret.expose_secret()),
                        ("refresh_token", refresh_token.expose_secret()),
                    ])
                    .finish();
                let resp = self
                    .http
                    .post(&url)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(form_body)
                    .send()
                    .await
                    .map_err(|e| format!("Google OAuth refresh request failed: {e}"))?;
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if !status.is_success() {
                    if body.contains("invalid_grant") {
                        return Err(crate::agent_guard::format_input_required(
                            "STATE_BACKUP_GDRIVE_AUTH_EXPIRED",
                            "state_backup.gdrive.oauth_refresh_token",
                            "Google OAuth 2.0 refresh token was revoked or expired (invalid_grant)",
                            "a fresh OAuth token by running `pgctl state gdrive-auth --env <path>`",
                        ));
                    }
                    return Err(format!(
                        "Google OAuth refresh failed (HTTP {status}): {}",
                        crate::redact::redact_line(&body)
                    ));
                }
                let parsed: TokenResponse = serde_json::from_str(&body)
                    .map_err(|e| format!("parse Google OAuth refresh response: {e}"))?;
                Ok(Zeroizing::new(parsed.access_token))
            }
        }
    }

    pub async fn verify_folder(&self, folder_id: &str) -> Result<String, String> {
        let token = self.access_token().await?;
        let url = format!(
            "{}/drive/v3/files/{}?supportsAllDrives=true&fields=id,name,mimeType,trashed,capabilities(canAddChildren)",
            self.api_base,
            urlencoding(folder_id)
        );
        let resp = self
            .http
            .get(&url)
            .header(AUTHORIZATION, format!("Bearer {}", token.as_str()))
            .send()
            .await
            .map_err(|e| format!("Google Drive verify_folder failed: {e}"))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "Google Drive folder '{folder_id}' unreachable (HTTP {status}): {}",
                crate::redact::redact_line(&body)
            ));
        }
        let meta: FolderMetadata = serde_json::from_str(&body)
            .map_err(|e| format!("parse Google Drive folder metadata: {e}"))?;
        if meta.mime_type != "application/vnd.google-apps.folder" {
            return Err(format!(
                "Google Drive ID '{}' is not a folder (mimeType={})",
                meta.id, meta.mime_type
            ));
        }
        if meta.trashed {
            return Err(format!("Google Drive folder '{}' is trashed", meta.id));
        }
        if let Some(caps) = &meta.capabilities {
            if !caps.can_add_children {
                return Err(format!(
                    "Google Drive folder '{}' does not grant write permission (canAddChildren=false)",
                    meta.id
                ));
            }
        }
        Ok(meta.name)
    }

    pub async fn upload_bundle(
        &self,
        folder_id: &str,
        filename: &str,
        ciphertext: &[u8],
        expected_sha256: &str,
        app_properties: &std::collections::BTreeMap<String, String>,
    ) -> Result<DriveFileInfo, String> {
        let token = self.access_token().await?;
        let boundary = format!("pgctl-boundary-{}", util::now_unix());
        let meta = serde_json::json!({
            "name": filename,
            "parents": [folder_id],
            "mimeType": "application/octet-stream",
            "description": "pgctl encrypted deployment state bundle (age/scrypt)",
            "appProperties": app_properties,
        });
        let meta_str = serde_json::to_string(&meta).map_err(|e| e.to_string())?;

        let mut body = Vec::with_capacity(meta_str.len() + ciphertext.len() + 256);
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Type: application/json; charset=UTF-8\r\n\r\n");
        body.extend_from_slice(meta_str.as_bytes());
        body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(ciphertext);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let url = format!(
            "{}/upload/drive/v3/files?uploadType=multipart&supportsAllDrives=true&fields=id,name,size,sha256Checksum,createdTime,appProperties",
            self.api_base
        );

        let mut last_err = String::new();
        for attempt in 0..3 {
            if attempt > 0 {
                let delay_ms = match attempt {
                    1 => 500,
                    _ => 1500,
                };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let resp = self
                .http
                .post(&url)
                .header(AUTHORIZATION, format!("Bearer {}", token.as_str()))
                .header(
                    CONTENT_TYPE,
                    format!("multipart/related; boundary={boundary}"),
                )
                .body(body.clone())
                .send()
                .await;
            match resp {
                Ok(r) => {
                    let status = r.status();
                    let text = r.text().await.unwrap_or_default();
                    if status.is_success() {
                        let info: DriveFileInfo = serde_json::from_str(&text)
                            .map_err(|e| format!("parse Drive upload response: {e}"))?;
                        if let Some(sz) = info.size.as_deref().and_then(|s| s.parse::<usize>().ok())
                        {
                            if sz != ciphertext.len() {
                                return Err(format!(
                                    "Google Drive upload size mismatch: sent {}, stored {}",
                                    ciphertext.len(),
                                    sz
                                ));
                            }
                        }
                        if let Some(remote_sha) = info.sha256_checksum.as_deref() {
                            if !remote_sha.eq_ignore_ascii_case(expected_sha256) {
                                return Err(format!(
                                    "Google Drive upload SHA-256 mismatch: expected {expected_sha256}, got {remote_sha}"
                                ));
                            }
                        }
                        return Ok(info);
                    }
                    if text.contains("storageQuotaExceeded") {
                        return Err(
                            "Google Drive rejected the Service Account upload with storageQuotaExceeded (service accounts have 0 GB quota on personal Gmail Drives). Either use a Google Workspace Shared Drive folder, or run `pgctl state gdrive-auth --env <path>` for personal OAuth 2.0."
                                .to_owned(),
                        );
                    }
                    last_err = format!("HTTP {status}: {}", crate::redact::redact_line(&text));
                    if status.as_u16() != 429 && !status.is_server_error() {
                        break;
                    }
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
        }
        Err(format!("Google Drive upload failed: {last_err}"))
    }

    pub async fn download_bundle(&self, file_id: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        let token = self.access_token().await?;
        let url = format!(
            "{}/drive/v3/files/{}?alt=media&supportsAllDrives=true",
            self.api_base,
            urlencoding(file_id)
        );
        let resp = self
            .http
            .get(&url)
            .header(AUTHORIZATION, format!("Bearer {}", token.as_str()))
            .send()
            .await
            .map_err(|e| format!("Google Drive download failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Google Drive download failed for '{file_id}' (HTTP {status}): {}",
                crate::redact::redact_line(&text)
            ));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("read Google Drive download stream: {e}"))?;
        if bytes.len() > MAX_DOWNLOAD_BYTES {
            return Err(format!(
                "downloaded Google Drive bundle exceeds {MAX_DOWNLOAD_BYTES} bytes"
            ));
        }
        Ok(Zeroizing::new(bytes.to_vec()))
    }

    pub async fn list_bundles(
        &self,
        folder_id: &str,
        deploy_name: Option<&str>,
    ) -> Result<Vec<DriveFileInfo>, String> {
        let token = self.access_token().await?;
        let mut q = format!(
            "'{folder_id}' in parents and trashed = false and appProperties has {{ key='pgctl_bundle' and value='1' }}"
        );
        if let Some(name) = deploy_name.filter(|s| !s.trim().is_empty()) {
            let safe = name.replace('\'', "");
            q.push_str(&format!(
                " and appProperties has {{ key='deploy_name' and value='{safe}' }}"
            ));
        }
        let url = format!(
            "{}/drive/v3/files?q={}&orderBy=createdTime%20desc&pageSize=100&supportsAllDrives=true&includeItemsFromAllDrives=true&fields=files(id,name,size,sha256Checksum,createdTime,appProperties)",
            self.api_base,
            urlencoding(&q)
        );
        let resp = self
            .http
            .get(&url)
            .header(AUTHORIZATION, format!("Bearer {}", token.as_str()))
            .send()
            .await
            .map_err(|e| format!("Google Drive list_bundles failed: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "Google Drive list_bundles failed (HTTP {status}): {}",
                crate::redact::redact_line(&text)
            ));
        }
        let parsed: FileListResponse = serde_json::from_str(&text)
            .map_err(|e| format!("parse Google Drive file list: {e}"))?;
        Ok(parsed.files)
    }

    pub async fn prune_old_bundles(
        &self,
        folder_id: &str,
        deploy_name: &str,
        keep: usize,
        keep_file_id: &str,
    ) -> Result<usize, String> {
        if keep == 0 {
            return Ok(0);
        }
        let files = self.list_bundles(folder_id, Some(deploy_name)).await?;
        let token = self.access_token().await?;
        let mut deleted = 0usize;
        let mut kept = 0usize;
        for f in files {
            if f.id == keep_file_id {
                kept += 1;
                continue;
            }
            if kept < keep {
                kept += 1;
                continue;
            }
            let url = format!(
                "{}/drive/v3/files/{}?supportsAllDrives=true",
                self.api_base,
                urlencoding(&f.id)
            );
            let resp = self
                .http
                .delete(&url)
                .header(AUTHORIZATION, format!("Bearer {}", token.as_str()))
                .send()
                .await;
            if let Ok(r) = resp {
                if r.status().is_success() {
                    deleted += 1;
                }
            }
        }
        Ok(deleted)
    }
}

fn resolve_service_account(
    cfg: &GdriveBackupConfig,
    secrets: &SecretMap,
) -> Result<Option<GdriveAuth>, String> {
    let raw_json = if let Some(ref_str) = cfg.service_account_json.as_deref() {
        let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
        lookup_secret(secrets, key).map(|s| Zeroizing::new(s.to_owned()))
    } else if let Some(path_str) = cfg
        .service_account_json_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let expanded = util::expand_tilde(Path::new(path_str));
        let meta = std::fs::metadata(&expanded).map_err(|e| {
            format!(
                "cannot read Google Service Account file {}: {e}",
                expanded.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(format!(
                    "[STATE_BACKUP_SA_INSECURE_PERMISSIONS] {} must be mode 0600 (run: chmod 600 {})",
                    expanded.display(),
                    expanded.display()
                ));
            }
        }
        let content = std::fs::read_to_string(&expanded)
            .map_err(|e| format!("read {}: {e}", expanded.display()))?;
        Some(Zeroizing::new(content))
    } else {
        None
    };

    let Some(json) = raw_json else {
        return Ok(None);
    };
    let parsed: ServiceAccountFile = serde_json::from_str(json.as_str())
        .map_err(|e| format!("parse Google Service Account JSON: {e}"))?;
    if parsed.account_type != "service_account" {
        return Err(format!(
            "Google Service Account JSON has type '{}', expected 'service_account'",
            parsed.account_type
        ));
    }
    Ok(Some(GdriveAuth::ServiceAccount {
        client_email: parsed.client_email,
        private_key_pem: Zeroizing::new(parsed.private_key),
        token_uri: parsed
            .token_uri
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{DEFAULT_OAUTH_BASE}/token")),
    }))
}

fn resolve_oauth_refresh(
    cfg: &GdriveBackupConfig,
    secrets: &SecretMap,
) -> Result<GdriveAuth, String> {
    let client_id = cfg
        .oauth_client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            crate::agent_guard::format_input_required(
                "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                "state_backup.gdrive.oauth_client_id",
                "Google Drive OAuth 2.0 credentials are missing",
                "Google Drive credentials (run `pgctl state gdrive-auth --env <path>` or set DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH)",
            )
        })?
        .to_owned();
    let secret_ref = cfg
        .oauth_client_secret
        .as_deref()
        .unwrap_or("deploy_state_gdrive_oauth_client_secret");
    let secret_key = secret_ref.strip_prefix("secret:").unwrap_or(secret_ref);
    let client_secret = lookup_secret(secrets, secret_key)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            crate::agent_guard::format_input_required(
                "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                "state_backup.gdrive.oauth_client_secret",
                "DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET is missing",
                "DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET (or run `pgctl state gdrive-auth --env <path>`)",
            )
        })?
        .to_owned();
    let token_ref = cfg
        .oauth_refresh_token
        .as_deref()
        .unwrap_or("deploy_state_gdrive_oauth_refresh_token");
    let token_key = token_ref.strip_prefix("secret:").unwrap_or(token_ref);
    let refresh_token = lookup_secret(secrets, token_key)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            crate::agent_guard::format_input_required(
                "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                "state_backup.gdrive.oauth_refresh_token",
                "DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN is missing",
                "DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN (run `pgctl state gdrive-auth --env <path>`)",
            )
        })?
        .to_owned();

    Ok(GdriveAuth::OauthRefreshToken {
        client_id,
        client_secret: SecretString::from(client_secret),
        refresh_token: SecretString::from(refresh_token),
    })
}

fn urlencoding(input: &str) -> String {
    url::form_urlencoded::byte_serialize(input.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct MockDriveState {
        files: HashMap<String, Vec<u8>>,
        names: HashMap<String, String>,
        times: HashMap<String, String>,
        next_id: usize,
        deleted: Vec<String>,
    }

    async fn spawn_mock_drive() -> (String, Arc<Mutex<MockDriveState>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let state = Arc::new(Mutex::new(MockDriveState::default()));
        let state_bg = Arc::clone(&state);

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let st = Arc::clone(&state_bg);
                tokio::spawn(async move {
                    let mut buf = Vec::with_capacity(8192);
                    let mut tmp = [0u8; 4096];
                    let header_end;
                    loop {
                        let n = sock.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = pos + 4;
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let mut lines = head.lines();
                    let req_line = lines.next().unwrap_or("");
                    let mut parts = req_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");
                    let content_len: usize = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.eq_ignore_ascii_case("content-length") {
                                v.trim().parse().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    while buf.len() < header_end + content_len {
                        let n = sock.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let body = &buf[header_end..(header_end + content_len).min(buf.len())];

                    let (status, ctype, resp_body): (&str, &str, Vec<u8>) = if method == "POST"
                        && target.starts_with("/token")
                    {
                        (
                            "200 OK",
                            "application/json",
                            br#"{"access_token":"mock-access-token"}"#.to_vec(),
                        )
                    } else if method == "GET"
                        && target.starts_with("/drive/v3/files/folder-1234567890")
                    {
                        (
                                "200 OK",
                                "application/json",
                                br#"{"id":"folder-1234567890","name":"pg-state","mimeType":"application/vnd.google-apps.folder","trashed":false,"capabilities":{"canAddChildren":true}}"#.to_vec(),
                            )
                    } else if method == "POST" && target.starts_with("/upload/drive/v3/files") {
                        // Extract second multipart part (octet-stream payload) after the second "\r\n\r\n"
                        let raw_str = String::from_utf8_lossy(body);
                        let boundary = head
                            .lines()
                            .find_map(|l| l.split("boundary=").nth(1))
                            .unwrap_or("")
                            .trim();
                        let marker = format!("--{boundary}");
                        let mut payload_bytes = Vec::new();
                        let mut file_name = "bundle.tar.zst.age".to_owned();
                        let mut pos = 0;
                        let mut part_idx = 0;
                        while let Some(found) = body[pos..]
                            .windows(marker.len())
                            .position(|w| w == marker.as_bytes())
                        {
                            let start = pos + found + marker.len();
                            if body[start..].starts_with(b"--") {
                                break;
                            }
                            let next_pos = body[start..]
                                .windows(marker.len())
                                .position(|w| w == marker.as_bytes())
                                .map(|p| start + p)
                                .unwrap_or(body.len());
                            let part = &body[start..next_pos];
                            if let Some(h_end) = part.windows(4).position(|w| w == b"\r\n\r\n") {
                                let content = &part[h_end + 4..];
                                let trimmed = content.strip_suffix(b"\r\n").unwrap_or(content);
                                if part_idx == 0 {
                                    if let Ok(meta) =
                                        serde_json::from_slice::<serde_json::Value>(trimmed)
                                    {
                                        if let Some(n) = meta.get("name").and_then(|v| v.as_str()) {
                                            file_name = n.to_owned();
                                        }
                                    }
                                } else if part_idx == 1 {
                                    payload_bytes = trimmed.to_vec();
                                }
                                part_idx += 1;
                            }
                            pos = next_pos;
                        }
                        let _ = raw_str;
                        let sha = util::sha256_bytes(&payload_bytes);
                        let size = payload_bytes.len();
                        let (id, created_time) = {
                            let mut g = st.lock().unwrap();
                            g.next_id += 1;
                            let id = format!("file-{}", g.next_id);
                            let ct = format!("2026-12-14T12:00:{:02}Z", g.next_id);
                            g.files.insert(id.clone(), payload_bytes);
                            g.names.insert(id.clone(), file_name.clone());
                            g.times.insert(id.clone(), ct.clone());
                            (id, ct)
                        };
                        let json = serde_json::json!({
                            "id": id,
                            "name": file_name,
                            "size": size.to_string(),
                            "sha256Checksum": sha,
                            "createdTime": created_time
                        });
                        (
                            "200 OK",
                            "application/json",
                            serde_json::to_vec(&json).unwrap(),
                        )
                    } else if method == "GET"
                        && target.starts_with("/drive/v3/files/")
                        && target.contains("alt=media")
                    {
                        let id = target
                            .trim_start_matches("/drive/v3/files/")
                            .split('?')
                            .next()
                            .unwrap_or("");
                        let g = st.lock().unwrap();
                        if let Some(bytes) = g.files.get(id) {
                            ("200 OK", "application/octet-stream", bytes.clone())
                        } else {
                            ("404 Not Found", "text/plain", b"not found".to_vec())
                        }
                    } else if method == "GET" && target.starts_with("/drive/v3/files") {
                        let g = st.lock().unwrap();
                        let mut items: Vec<(String, serde_json::Value)> = g
                            .files
                            .iter()
                            .map(|(id, bytes)| {
                                let ct = g.times.get(id).cloned().unwrap_or_default();
                                let val = serde_json::json!({
                                    "id": id,
                                    "name": g.names.get(id).cloned().unwrap_or_default(),
                                    "size": bytes.len().to_string(),
                                    "sha256Checksum": util::sha256_bytes(bytes),
                                    "createdTime": ct
                                });
                                (ct, val)
                            })
                            .collect();
                        items.sort_by(|a, b| b.0.cmp(&a.0));
                        let files: Vec<serde_json::Value> =
                            items.into_iter().map(|(_, v)| v).collect();
                        let json = serde_json::json!({ "files": files });
                        (
                            "200 OK",
                            "application/json",
                            serde_json::to_vec(&json).unwrap(),
                        )
                    } else if method == "DELETE" && target.starts_with("/drive/v3/files/") {
                        let id = target
                            .trim_start_matches("/drive/v3/files/")
                            .split('?')
                            .next()
                            .unwrap_or("")
                            .to_owned();
                        st.lock().unwrap().deleted.push(id.clone());
                        st.lock().unwrap().files.remove(&id);
                        ("204 No Content", "text/plain", Vec::new())
                    } else {
                        ("404 Not Found", "text/plain", b"unhandled".to_vec())
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        resp_body.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(&resp_body).await;
                });
            }
        });

        (format!("http://{addr}"), state)
    }

    #[tokio::test]
    async fn gdrive_oauth_upload_download_drill_and_disaster_restore_round_trip() {
        let (base_url, mock_state) = spawn_mock_drive().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        let pki_dir = dir.path().join("pki");
        std::fs::create_dir_all(&pki_dir).expect("pki");

        let kms = "9f8e7d6c5b4a392817263544536271808a9bacbdcedfe0f1a2b3c4d5e6f70819";
        let kek = "v1:a4c9e2f71b83d6059e3f4a7c8b2d1e6f0a5c8b7d9e3f2a1c4b6d8e0f1a2c3b4d";
        let bkp = "7d3e9a1c5b8f2046e7d3c9a1b5f802461a9c3e7d5b2f8046c3e1a9d7f5b20486";
        std::fs::write(
            &env_path,
            format!(
                "DEPLOY_NAME=prod-drill\nDEPLOY_ENV=development\nDEPLOY_TARGET_HOST=127.0.0.1\n\
                 TLS_PKI_DIR={}\n\
                 AUTO_GENERATE_MISSING_SECRETS=false\n\
                 KMS_MASTER_KEY={kms}\n\
                 OBJECT_STORAGE_KEK_KEYRING={kek}\n\
                 BACKUP_ENCRYPTION_KEY_HEX={bkp}\n\
                 DEPLOY_STATE_BACKUP_ENABLED=true\n\
                 DEPLOY_STATE_BACKUP_PASSPHRASE=correct-horse-battery-staple-99\n\
                 DEPLOY_STATE_GDRIVE_FOLDER_ID=folder-1234567890\n\
                 DEPLOY_STATE_GDRIVE_AUTH_MODE=oauth_refresh_token\n\
                 DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID=123456-test.apps.googleusercontent.com\n\
                 DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET=GOCSPX-test-client-secret-value\n\
                 DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN=1//04test-refresh-token-value\n",
                pki_dir.display()
            ),
        )
        .expect("write env");
        std::fs::set_permissions(&env_path, std::fs::Permissions::from_mode(0o600)).expect("chmod");

        let cli = crate::cli::Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(env_path.clone()),
            command: crate::cli::Command::Version,
        };
        let mut loaded =
            crate::config_load::load_deployment_source(&cli, None, None).expect("load");
        loaded.config.state_backup.gdrive.endpoint_override = Some(base_url.clone());

        // Generate real internal PKI so the 8-point drill verifies the full CA + leaves.
        let pki_paths = crate::pki::issue::PkiPaths::new(&pki_dir);
        let now_i64 = util::now_unix() as i64;
        crate::pki::issue::create_ca(
            &pki_paths,
            crate::pki::issue::CaOptions {
                root_days: 3650,
                intermediate_days: 365,
            },
            now_i64,
        )
        .expect("create_ca");
        let ca = crate::pki::issue::load_ca(&pki_paths).expect("load_ca");
        let specs =
            crate::pki::catalog::topology_specs(&loaded.config, loaded.config.tls.leaf_days.max(1));
        for spec in &specs {
            crate::pki::issue::issue_leaf(&pki_paths, &ca, spec, now_i64, false, 0)
                .expect("issue_leaf");
        }

        let client = GdriveClient::from_config(&loaded.config.state_backup.gdrive, &loaded.secrets)
            .expect("client");
        client
            .verify_folder("folder-1234567890")
            .await
            .expect("verify_folder");

        let passphrase = SecretString::from("correct-horse-battery-staple-99".to_owned());
        let sealed = crate::state_backup::bundle::build_and_seal_bundle(
            &loaded,
            &loaded.state_root,
            &passphrase,
            &crate::state_backup::bundle::BundleBuildOptions::default(),
        )
        .expect("seal");
        let bundle_filename = format!("{}.tar.zst.age", sealed.manifest.bundle_id);

        let uploaded = client
            .upload_bundle(
                "folder-1234567890",
                &bundle_filename,
                &sealed.ciphertext,
                &sealed.bundle_sha256,
                &std::collections::BTreeMap::new(),
            )
            .await
            .expect("upload");

        let listed = client
            .list_bundles("folder-1234567890", Some("prod-drill"))
            .await
            .expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, uploaded.id);

        // Simulate fresh control host: delete local deploy.env + PKI.
        std::fs::remove_file(&env_path).expect("rm env");
        std::fs::remove_dir_all(&pki_dir).expect("rm pki");

        // Download from mock Drive & run the 8-point pre-deploy scratch drill.
        let downloaded = client
            .download_bundle(&uploaded.id)
            .await
            .expect("download");
        let drill = crate::state_backup::drill::run_bundle_restore_drill(
            &downloaded,
            Some(&sealed.bundle_sha256),
            &passphrase,
            Some(&loaded),
        )
        .expect("drill pass");
        assert!(drill.passed);
        assert!(drill.restored_pki_ca_sha256.is_some());

        // Corrupted download MUST abort drill.
        let mut corrupted = downloaded.to_vec();
        corrupted[0] ^= 0xff;
        let bad_drill = crate::state_backup::drill::run_bundle_restore_drill(
            &corrupted,
            Some(&sealed.bundle_sha256),
            &passphrase,
            Some(&loaded),
        );
        assert!(bad_drill.is_err(), "corrupted download must fail drill");

        // Restore into a fresh recovery directory and verify modes + critical data keys + PKI.
        let restore_dir = dir.path().join("recovered");
        std::fs::create_dir_all(&restore_dir).expect("mkdir");
        let _manifest = crate::state_backup::bundle::open_and_unpack_bundle(
            &downloaded,
            &passphrase,
            &restore_dir,
        )
        .expect("restore");
        let restored_env =
            std::fs::read_to_string(restore_dir.join("source/deploy.hydrated.env")).expect("env");
        assert!(restored_env.contains(kms));
        assert!(restored_env.contains(kek));
        assert!(restored_env.contains(bkp));
        let env_mode = std::fs::metadata(restore_dir.join("source/deploy.hydrated.env"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(env_mode, 0o600);
        let pki_mode = std::fs::metadata(restore_dir.join("pki"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(pki_mode, 0o700);
        let key_mode = std::fs::metadata(restore_dir.join("pki/internal-ca.key"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(key_mode, 0o600);

        // Upload a second bundle and verify retention pruning deletes the older one.
        let uploaded2 = client
            .upload_bundle(
                "folder-1234567890",
                &format!("{}-2.tar.zst.age", sealed.manifest.bundle_id),
                &sealed.ciphertext,
                &sealed.bundle_sha256,
                &std::collections::BTreeMap::new(),
            )
            .await
            .expect("upload2");
        client
            .prune_old_bundles("folder-1234567890", "prod-drill", 1, &uploaded2.id)
            .await
            .expect("prune");
        assert!(!mock_state.lock().unwrap().deleted.is_empty());
    }
}
