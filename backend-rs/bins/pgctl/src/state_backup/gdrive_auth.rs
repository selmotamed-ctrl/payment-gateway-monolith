//! One-time loopback OAuth 2.0 + PKCE setup helper (`pgctl state gdrive-auth`).
//!
//! Binds `127.0.0.1:0`, prints the Google authorization URL with `access_type=offline` and
//! `prompt=consent`, receives the callback code, exchanges it for a refresh token, optionally
//! creates the backup folder, and writes `DEPLOY_STATE_GDRIVE_*` atomically (`0600`) to `.env`.

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::Duration;

use base64::Engine;
use rand::RngCore;
use reqwest::header::AUTHORIZATION;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::util;

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";

#[derive(Debug, Deserialize)]
struct OAuthTokenResp {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreatedFolderResp {
    id: String,
}

pub struct GdriveAuthOutcome {
    pub folder_id: String,
    pub updated_env_path: Option<String>,
}

pub async fn run_loopback_oauth(
    client_id: &str,
    client_secret: &SecretString,
    create_folder_name: Option<&str>,
    existing_folder_id: Option<&str>,
    env_out_path: Option<&Path>,
) -> Result<GdriveAuthOutcome, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind 127.0.0.1:0 for OAuth callback: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("read callback port: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let mut state_bytes = [0u8; 24];
    let mut verifier_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut state_bytes);
    rand::rng().fill_bytes(&mut verifier_bytes);
    let state = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(state_bytes);
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(verifier.as_bytes()));

    let scope = if existing_folder_id.is_some() {
        "https://www.googleapis.com/auth/drive"
    } else {
        "https://www.googleapis.com/auth/drive.file"
    };

    let auth_url = format!(
        "{GOOGLE_AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}&code_challenge={}&code_challenge_method=S256",
        enc(client_id),
        enc(&redirect_uri),
        enc(scope),
        enc(&state),
        enc(&challenge),
    );

    eprintln!("Open this URL in your browser to authorize Google Drive backups:\n\n  {auth_url}\n");
    eprintln!("Waiting up to 300s on {redirect_uri} ...");

    let code = tokio::time::timeout(Duration::from_secs(300), accept_callback(listener, &state))
        .await
        .map_err(|_| "timed out waiting for Google OAuth browser callback (300s)".to_owned())??;

    let _ = rustls::crypto::ring::default_provider().install_default();
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("build HTTP client: {e}"))?;

    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(&[
            ("code", code.as_str()),
            ("client_id", client_id),
            ("client_secret", client_secret.expose_secret()),
            ("redirect_uri", redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier.as_str()),
        ])
        .finish();
    let token_resp = http
        .post(GOOGLE_TOKEN_URL)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(form_body)
        .send()
        .await
        .map_err(|e| format!("exchange OAuth code: {e}"))?;
    let status = token_resp.status();
    let body = token_resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Google OAuth code exchange failed (HTTP {status}): {}",
            crate::redact::redact_line(&body)
        ));
    }
    let parsed: OAuthTokenResp =
        serde_json::from_str(&body).map_err(|e| format!("parse OAuth token JSON: {e}"))?;
    let refresh_token = parsed.refresh_token.ok_or_else(|| {
        "Google OAuth did not return a refresh_token (ensure prompt=consent and a Desktop/Web OAuth client)"
            .to_owned()
    })?;

    let folder_id = if let Some(existing) = existing_folder_id.filter(|s| !s.trim().is_empty()) {
        existing.trim().to_owned()
    } else {
        let name = create_folder_name.unwrap_or("pgctl-state-backups");
        let resp = http
            .post(format!(
                "{GOOGLE_DRIVE_FILES_URL}?supportsAllDrives=true&fields=id"
            ))
            .header(AUTHORIZATION, format!("Bearer {}", parsed.access_token))
            .json(&serde_json::json!({
                "name": name,
                "mimeType": "application/vnd.google-apps.folder",
            }))
            .send()
            .await
            .map_err(|e| format!("create Google Drive folder: {e}"))?;
        let f_status = resp.status();
        let f_body = resp.text().await.unwrap_or_default();
        if !f_status.is_success() {
            return Err(format!(
                "create Google Drive folder failed (HTTP {f_status}): {}",
                crate::redact::redact_line(&f_body)
            ));
        }
        let created: CreatedFolderResp =
            serde_json::from_str(&f_body).map_err(|e| format!("parse created folder: {e}"))?;
        created.id
    };

    let updated_env_path = if let Some(path) = env_out_path {
        upsert_env_gdrive_creds(
            path,
            client_id,
            client_secret.expose_secret(),
            &refresh_token,
            &folder_id,
        )?;
        Some(path.display().to_string())
    } else {
        None
    };

    Ok(GdriveAuthOutcome {
        folder_id,
        updated_env_path,
    })
}

async fn accept_callback(listener: TcpListener, expected_state: &str) -> Result<String, String> {
    let (mut socket, _) = listener
        .accept()
        .await
        .map_err(|e| format!("accept OAuth callback: {e}"))?;
    let mut buf = vec![0u8; 8192];
    let n = socket
        .read(&mut buf)
        .await
        .map_err(|e| format!("read OAuth callback: {e}"))?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or_default();
    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
    let parsed_url = url::Url::parse(&format!("http://127.0.0.1{path}"))
        .map_err(|e| format!("parse OAuth callback URL: {e}"))?;

    let mut code = None;
    let mut state = None;
    let mut err = None;
    for (k, v) in parsed_url.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => err = Some(v.into_owned()),
            _ => {}
        }
    }

    let ok = err.is_none() && state.as_deref() == Some(expected_state) && code.is_some();
    let html = if ok {
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body><h2>pgctl Google Drive authorization complete</h2><p>You can close this tab and return to your terminal.</p></body></html>"
    } else {
        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body><h2>Authorization failed</h2><p>Check the pgctl terminal output.</p></body></html>"
    };
    let _ = socket.write_all(html.as_bytes()).await;
    let _ = socket.shutdown().await;

    if let Some(e) = err {
        return Err(format!("Google OAuth returned error: {e}"));
    }
    if state.as_deref() != Some(expected_state) {
        return Err("Google OAuth state mismatch".to_owned());
    }
    code.ok_or_else(|| "Google OAuth callback missing authorization code".to_owned())
}

fn upsert_env_gdrive_creds(
    path: &Path,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
    folder_id: &str,
) -> Result<(), String> {
    let existing = if path.exists() {
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?
    } else {
        String::new()
    };
    let updates = [
        ("DEPLOY_STATE_BACKUP_ENABLED", "true"),
        ("DEPLOY_STATE_GDRIVE_AUTH_MODE", "oauth-refresh-token"),
        ("DEPLOY_STATE_GDRIVE_FOLDER_ID", folder_id),
        ("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID", client_id),
        ("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET", client_secret),
        ("DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN", refresh_token),
    ];
    let mut seen = std::collections::BTreeSet::new();
    let mut out_lines = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim_start();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim();
                if let Some((_, new_val)) = updates.iter().find(|(uk, _)| *uk == key) {
                    out_lines.push(format!("{key}=\"{new_val}\""));
                    seen.insert(key);
                    continue;
                }
            }
        }
        out_lines.push(line.to_owned());
    }
    for (k, v) in updates {
        if !seen.contains(k) {
            out_lines.push(format!("{k}=\"{v}\""));
        }
    }
    let mut final_text = out_lines.join("\n");
    final_text.push('\n');
    util::write_atomic(path, final_text.as_bytes(), 0o600)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(())
}

fn enc(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}
