//! DB-backed P1-T04 tests for Sandbox emulated provider provisioning.
//!
//! Creates a throwaway PostgreSQL database (migrated from the Rust migration history), runs the
//! real Fake Rails credential provisioning HTTP path against a local stub server, and verifies:
//! - all 20 provider families are provisioned in the Sandbox plane only;
//! - a second run is idempotent (no row/credential version churn, no re-issuance);
//! - suspended gateways, operator route tuning and rail blocks are preserved;
//! - official-provider gateway collisions are skipped and left untouched;
//! - a Live-plane database is refused and `seed base` creates no emulated rows;
//! - `seed_platform_credential_sets` never creates/overwrites official or empty credentials.
//!
//! Set `REQUIRE_DB_TESTS=1` to fail (instead of skip) when PostgreSQL is unreachable.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_rs::routes::fake_rails_control::ControlEndpoint;
use core_rs::seed::{
    fixture_catalog, seed_base, seed_platform_credential_sets, seed_sandbox_providers,
    seed_testing_live_providers, SandboxProviderSeedOptions, SeedOptions,
};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned())
}

fn require_db_tests() -> bool {
    std::env::var("REQUIRE_DB_TESTS")
        .ok()
        .is_some_and(|value| matches!(value.trim(), "1" | "true" | "TRUE" | "yes"))
}

fn admin_url(base: &str) -> String {
    let mut url = url::Url::parse(base).expect("database URL");
    url.set_path("/postgres");
    url.to_string()
}

fn url_for_database(base: &str, database: &str) -> String {
    let mut url = url::Url::parse(base).expect("database URL");
    url.set_path(&format!("/{database}"));
    url.to_string()
}

struct TempDb {
    name: String,
    pool: PgPool,
}

async fn reachable(url: &str) -> bool {
    let attempt = PgPool::connect(url);
    match tokio::time::timeout(Duration::from_secs(3), attempt).await {
        Ok(Ok(pool)) => {
            pool.close().await;
            true
        }
        Ok(Err(error)) => {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            false
        }
        Err(_) => {
            eprintln!("SKIP: PostgreSQL did not answer within 3 s at {url}");
            false
        }
    }
}

async fn create_temp_database(base_url: &str) -> Result<TempDb, String> {
    let name = format!("seed_sbx_{}", Uuid::new_v4().simple());
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url(base_url))
        .await
        .map_err(|error| format!("connect admin database: {error}"))?;
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .execute(&admin)
        .await
        .map_err(|error| format!("create database {name}: {error}"))?;
    admin.close().await;

    let url = url_for_database(base_url, &name);
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&url)
        .await
        .map_err(|error| format!("connect fresh database {name}: {error}"))?;
    let migrator = core_rs::migrate::Migrator::load_default().map_err(|error| error.to_string())?;
    migrator
        .deploy(&pool)
        .await
        .map_err(|error| format!("migrate fresh database: {error}"))?;
    Ok(TempDb { name, pool })
}

async fn stamp_plane(pool: &PgPool, plane: &str, allow_fake_rails: bool) -> Result<(), String> {
    sqlx::query("UPDATE system_execution_plane SET plane = $1, allow_fake_rails = $2 WHERE id = 1")
        .bind(plane)
        .bind(allow_fake_rails)
        .execute(pool)
        .await
        .map_err(|error| format!("stamp execution plane {plane}: {error}"))?;
    Ok(())
}

async fn drop_temp_database(db: TempDb, base_url: &str) {
    db.pool.close().await;
    if let Ok(admin) = PgPool::connect(&admin_url(base_url)).await {
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)",
            db.name
        )))
        .execute(&admin)
        .await;
        admin.close().await;
    }
}

/// Minimal local HTTP stub of the Fake Rails control-plane credential endpoint and provider
/// credential-check endpoint.
struct StubFakeRails {
    base_url: String,
    issued: Arc<AtomicUsize>,
    checked: Arc<AtomicUsize>,
    issued_planes: Arc<Mutex<Vec<String>>>,
    checked_planes: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

/// Generates a runtime-only test RSA public key (no private key is committed).
fn test_rsa_public_key_pem() -> String {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let generated = Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
        ])
        .output()
        .expect("openssl genpkey");
    assert!(generated.status.success(), "openssl genpkey failed");
    let private = String::from_utf8(generated.stdout).expect("private pem utf8");
    let mut child = Command::new("openssl")
        .args(["pkey", "-pubout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("openssl pkey");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(private.as_bytes())
        .expect("write private pem");
    let output = child.wait_with_output().expect("openssl pkey output");
    assert!(output.status.success(), "openssl pkey failed");
    String::from_utf8(output.stdout).expect("public pem utf8")
}

/// Generates a valid one-off client certificate and private key for the stub mTLS issuer.
fn test_client_identity() -> (String, String) {
    let key = rcgen::KeyPair::generate().expect("generate stub client key");
    let mut params = rcgen::CertificateParams::new(vec!["stub-fake-rails-client".to_owned()])
        .expect("stub client cert params");
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
    let certificate = params
        .self_signed(&key)
        .expect("self-sign stub client certificate");
    (certificate.pem(), key.serialize_pem())
}

impl StubFakeRails {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub Fake Rails");
        let port = listener.local_addr().expect("stub addr").port();
        let issued = Arc::new(AtomicUsize::new(0));
        let checked = Arc::new(AtomicUsize::new(0));
        let issued_planes = Arc::new(Mutex::new(Vec::<String>::new()));
        let checked_planes = Arc::new(Mutex::new(Vec::<String>::new()));
        let issued_task = issued.clone();
        let checked_task = checked.clone();
        let issued_planes_task = issued_planes.clone();
        let checked_planes_task = checked_planes.clone();
        let public_key = test_rsa_public_key_pem();
        let (client_certificate, client_private_key) = test_client_identity();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let issued = issued_task.clone();
                let checked = checked_task.clone();
                let issued_planes = issued_planes_task.clone();
                let checked_planes = checked_planes_task.clone();
                let public_key = public_key.clone();
                let client_certificate = client_certificate.clone();
                let client_private_key = client_private_key.clone();
                tokio::spawn(async move {
                    let mut buffer = Vec::new();
                    let mut chunk = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_length = 0usize;
                    loop {
                        let Ok(read) =
                            tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
                                .await
                        else {
                            return;
                        };
                        let Ok(read) = read else { return };
                        if read == 0 {
                            break;
                        }
                        buffer.extend_from_slice(&chunk[..read]);
                        if header_end.is_none() {
                            if let Some(index) =
                                buffer.windows(4).position(|window| window == b"\r\n\r\n")
                            {
                                header_end = Some(index);
                                let head = String::from_utf8_lossy(&buffer[..index]);
                                for line in head.lines() {
                                    if let Some((name, value)) = line.split_once(':') {
                                        if name.eq_ignore_ascii_case("content-length") {
                                            content_length =
                                                value.trim().parse::<usize>().unwrap_or(0);
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(index) = header_end {
                            if buffer.len() >= index + 4 + content_length {
                                break;
                            }
                        }
                    }
                    let Some(index) = header_end else { return };
                    let head = String::from_utf8_lossy(&buffer[..index]).into_owned();
                    let line = head.lines().next().unwrap_or_default();
                    let mut parts = line.split_whitespace();
                    let method = parts.next().unwrap_or_default();
                    let path = parts.next().unwrap_or_default();
                    let body_bytes = buffer
                        .get(index + 4..index + 4 + content_length)
                        .unwrap_or_default();
                    let quoted_plane = |header_name: &str| {
                        head.lines().find_map(|line| {
                            line.split_once(':').and_then(|(name, value)| {
                                name.trim()
                                    .eq_ignore_ascii_case(header_name)
                                    .then(|| value.trim().trim_matches('"').to_owned())
                            })
                        })
                    };
                    let (status, body) = if method == "POST"
                        && path.starts_with("/control/v1/providers/")
                        && path.ends_with("/credentials")
                    {
                        let header_plane = quoted_plane("x-pg-plane");
                        if let Ok(parsed) = serde_json::from_slice::<Value>(body_bytes) {
                            if let Some(plane) = parsed
                                .get("executionPlane")
                                .or_else(|| parsed.get("plane"))
                                .and_then(Value::as_str)
                            {
                                issued_planes.lock().expect("lock").push(format!(
                                    "{plane}|{}",
                                    header_plane.as_deref().unwrap_or("")
                                ));
                            }
                        }
                        let provider = path
                            .trim_start_matches("/control/v1/providers/")
                            .trim_end_matches("/credentials")
                            .trim_matches('/')
                            .to_owned();
                        let n = issued.fetch_add(1, Ordering::SeqCst) + 1;
                        let key_id = format!("frk_stub_{provider}_{n}");
                        // Real Fake Rails derives a lowercase-hex HMAC secret for REQUEST_SIGNATURE
                        // credentials; mirror that shape so the manifest's HEX secret encoding is
                        // exercised by Moamalat's credential verification check.
                        let secret = if provider == "moamalat" {
                            format!("{n:064x}")
                        } else {
                            format!("frs_stub_secret_{provider}_{n}")
                        };
                        let webhook_secret = format!("frs_wh_stub_{provider}_{n}");
                        let mut body = json!({
                            "credential": {
                                "id": format!("cred-{provider}-{n}"),
                                "provider": provider,
                                "keyId": key_id,
                                "status": "ACTIVE"
                            },
                            "keyId": key_id,
                            "apiKey": key_id,
                            "secret": secret,
                            "apiSecret": secret,
                            "webhookSecret": webhook_secret,
                            "token": format!("{key_id}.{secret}")
                        });
                        if matches!(provider.as_str(), "onepay" | "neompay") {
                            body["clientCertificate"] = json!(client_certificate);
                            body["privateKey"] = json!(client_private_key);
                        }
                        if provider == "evo_pay" {
                            body["webhookPublicKey"] = json!(public_key);
                        }
                        (201, body)
                    } else if method == "POST"
                        && path.starts_with("/providers/")
                        && (path.ends_with("/v1/oauth/token")
                            || path.ends_with("/v1/api/v1/auth/token"))
                    {
                        // Mirror real Fake Rails: the token endpoint resolves the credential in
                        // the plane named by `x-pg-plane` and refuses a credential from another
                        // plane. A token request that drops the caller's plane header must fail.
                        match quoted_plane("x-pg-plane").as_deref() {
                            Some("LIVE" | "SANDBOX") => (
                                200,
                                json!({
                                    "access_token": "stub-access-token",
                                    "token_type": "Bearer",
                                    "expires_in": 3600
                                }),
                            ),
                            _ => (
                                403,
                                json!({
                                    "code": "FORBIDDEN_CREDENTIAL",
                                    "message": "The provider credential is not valid for this execution plane"
                                }),
                            ),
                        }
                    } else if method == "GET"
                        && path.starts_with("/providers/")
                        && path.ends_with("/v1/credential/check")
                    {
                        if let Some(plane) = quoted_plane("x-pg-plane") {
                            checked_planes.lock().expect("lock").push(plane);
                        }
                        let n = checked.fetch_add(1, Ordering::SeqCst) + 1;
                        (
                            200,
                            json!({
                                "status": "ok",
                                "credentialStatus": "VALID",
                                "check": n
                            }),
                        )
                    } else {
                        (404, json!({"code": "NOT_FOUND", "message": "stub route"}))
                    };
                    let body_text = body.to_string();
                    let response = format!(
                        "HTTP/1.1 {status} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body_text}",
                        if status == 201 { "Created" } else if status == 200 { "OK" } else { "Not Found" },
                        body_text.len()
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://127.0.0.1:{port}"),
            issued,
            checked,
            issued_planes,
            checked_planes,
            task,
        }
    }
}

impl Drop for StubFakeRails {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn options_for(db_name: &str, stub: &StubFakeRails) -> SandboxProviderSeedOptions {
    SandboxProviderSeedOptions {
        public_base_url: stub.base_url.clone(),
        browser_base_url: Some(stub.base_url.clone()),
        allowed_hosts: vec!["127.0.0.1".to_owned()],
        target_db_name: Some(db_name.to_owned()),
        control: Some(ControlEndpoint::at(
            &stub.base_url,
            Some("stub-control-token".to_owned()),
        )),
        provisioner: None,
    }
}

fn base64_master_key() -> String {
    // 32 bytes encoded as base64 for KMS_MASTER_KEY (vault key material). Test-only.
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode([9_u8; 32])
}

async fn table_counts(pool: &PgPool) -> Vec<(&'static str, i64)> {
    let queries: [(&'static str, &'static str); 15] = [
        ("gateways", "SELECT count(*) FROM gateways"),
        ("gateway_versions", "SELECT count(*) FROM gateway_versions"),
        (
            "gateway_environments",
            "SELECT count(*) FROM gateway_environments",
        ),
        ("gateway_auth", "SELECT count(*) FROM gateway_auth"),
        ("gateway_settings", "SELECT count(*) FROM gateway_settings"),
        ("rails", "SELECT count(*) FROM rails"),
        ("rail_fields", "SELECT count(*) FROM rail_fields"),
        ("rail_routes", "SELECT count(*) FROM rail_routes"),
        ("flows", "SELECT count(*) FROM flows"),
        ("flow_steps", "SELECT count(*) FROM flow_steps"),
        ("status_rules", "SELECT count(*) FROM status_rules"),
        ("crypto_profiles", "SELECT count(*) FROM crypto_profiles"),
        (
            "confirmation_channels",
            "SELECT count(*) FROM confirmation_channels",
        ),
        ("credential_sets", "SELECT count(*) FROM credential_sets"),
        ("audit_log", "SELECT count(*) FROM audit_log"),
    ];
    let mut out = Vec::new();
    for (name, sql) in queries {
        let count: i64 = sqlx::query_scalar(sql).fetch_one(pool).await.expect(sql);
        out.push((name, count));
    }
    out
}

#[tokio::test]
async fn sandbox_providers_seed_all_twenty_families_idempotently_and_safely() {
    let base_url = database_url();
    if !reachable(&base_url).await {
        if require_db_tests() {
            panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {base_url}");
        }
        return;
    }
    std::env::set_var("KMS_MASTER_KEY", base64_master_key());
    let stub = StubFakeRails::start().await;

    // ------------------------------------------------------------------
    // Scenario A: complete Sandbox provisioning, idempotency, preservation.
    // ------------------------------------------------------------------
    let db = create_temp_database(&base_url)
        .await
        .expect("fresh migrated database");
    let pool = db.pool.clone();
    let result: Result<(), String> = async {
        stamp_plane(&pool, "SANDBOX", true).await?;
        seed_base(&pool, &SeedOptions::default())
            .await
            .map_err(|error| format!("base seed: {error}"))?;
        let gateways_before: i64 = sqlx::query_scalar("SELECT count(*) FROM gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(gateways_before, 0, "base seed must seed no gateways");

        let options = options_for(&db.name, &stub);
        let first = seed_sandbox_providers(&pool, &options)
            .await
            .map_err(|error| format!("first sandbox seed: {error}"))?;
        assert_eq!(first.providers, 20, "{first:?}");
        assert_eq!(first.created, 20, "{first:?}");
        assert_eq!(first.updated, 0, "{first:?}");
        assert_eq!(first.unchanged, 0, "{first:?}");
        assert_eq!(first.skipped, 0, "{first:?}");
        assert_eq!(first.gateways, 20);
        assert_eq!(first.rails, 20);
        assert_eq!(first.routes, 20);
        assert_eq!(first.versions, 20);
        assert_eq!(first.flows, 100, "5 phases per family");
        assert_eq!(first.channels, 60, "WEBHOOK + POLL + STATEMENT per family");
        assert_eq!(first.credentials_created, 20);
        assert_eq!(first.credentials_updated, 0);
        assert_eq!(first.credentials_unchanged, 0);
        assert_eq!(first.credential_checks, 20);
        assert!(first.collisions.is_empty(), "{:?}", first.collisions);
        assert_eq!(stub.issued.load(Ordering::SeqCst), 20);
        assert!(stub.checked.load(Ordering::SeqCst) >= 20);

        // All 20 manifest families exist on the Sandbox plane with the right classification.
        let families: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT code, provider_family, provider_source::text, provider_environment::text \
             FROM gateways ORDER BY code",
        )
        .fetch_all(&pool)
        .await
        .map_err(|error| format!("gateways: {error}"))?;
        assert_eq!(families.len(), 20);
        let catalog = fixture_catalog().map_err(|error| error.to_string())?;
        for entry in &catalog.catalogue {
            let code = &entry.gateways[0].code;
            let row = families
                .iter()
                .find(|(gateway, _, _, _)| gateway == code)
                .unwrap_or_else(|| panic!("{code} missing"));
            assert_eq!(row.1, *code, "provider_family of {code}");
            assert_eq!(row.2, "EMULATED_FAKE_RAILS");
            assert_eq!(row.3, "EMULATOR");
        }
        let non_sandbox_envs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM gateway_environments WHERE env <> 'SANDBOX'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(non_sandbox_envs, 0);
        let live_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM gateways WHERE provider_source <> 'EMULATED_FAKE_RAILS' \
             OR provider_environment <> 'EMULATOR'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(live_rows, 0);
        let suspended_or_retired: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM gateways WHERE status IN ('SUSPENDED','RETIRED')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(suspended_or_retired, 0);
        let active_gateways: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM gateways WHERE active_version_id IS NOT NULL AND status = 'LIVE'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(active_gateways, 20);

        // Every gateway has its manifest-derived WEBHOOK channel and crypto profile.
        let webhook_channels: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM confirmation_channels c \
             JOIN gateway_versions v ON v.id = c.gateway_version_id \
             JOIN gateways g ON g.id = v.gateway_id \
             JOIN crypto_profiles p ON p.id = c.crypto_profile_id \
             WHERE c.type = 'WEBHOOK' AND c.execution_plane = 'SANDBOX' \
               AND c.verify_method IN ('HMAC_BODY','RSA') \
               AND p.purpose = 'INBOUND_VERIFY' AND c.signature_header IS NOT NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(webhook_channels, 20);

        // Credentials are sealed, verified and never contain plaintext issued secrets.
        let credential_rows: Vec<(String, String, Value, String)> = sqlx::query_as(
            "SELECT g.code, c.status::text, c.entries_ciphertext, c.owner_type::text \
             FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id ORDER BY g.code",
        )
        .fetch_all(&pool)
        .await
        .map_err(|error| format!("credential sets: {error}"))?;
        assert_eq!(credential_rows.len(), 20);
        for (code, status, entries, owner_type) in &credential_rows {
            assert_eq!(status, "VERIFIED", "{code}");
            assert_eq!(owner_type, "PLATFORM", "{code}");
            let text = entries.to_string();
            assert!(
                !text.contains("frs_stub_secret"),
                "{code} leaked plaintext secret"
            );
            assert!(
                !text.contains("frs_wh_stub"),
                "{code} leaked plaintext webhook secret"
            );
            let array = entries.as_array().expect("entries array");
            assert!(array.len() >= 5, "{code} entries");
            let get = |key: &str| {
                array
                    .iter()
                    .find(|entry| entry.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            };
            let secret = get("secret").unwrap_or_else(|| panic!("{code} secret entry"));
            assert_eq!(secret.get("isSecret"), Some(&json!(true)));
            let sealed = secret
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(sealed.contains(':'), "{code} secret is not ciphertext");
            assert_eq!(secret.get("secretVersion"), Some(&json!(1)));
            assert!(!sealed.contains("frs_stub_secret"));
            let webhook_secret =
                get("webhook_secret").unwrap_or_else(|| panic!("{code} webhook_secret entry"));
            assert_eq!(webhook_secret.get("isSecret"), Some(&json!(true)));
            let sealed_webhook = webhook_secret
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                sealed_webhook.contains(':'),
                "{code} webhook secret is not ciphertext"
            );
            assert_ne!(
                sealed_webhook, sealed,
                "{code} webhook secret must be independent"
            );
            assert!(get("webhookSecret").is_some(), "{code} webhookSecret alias");
            assert!(get("__emulator_credential_id").is_some(), "{code} marker");
            if code == "evo_pay" {
                let key = get("publicKey").expect("evo_pay public key");
                assert_eq!(key.get("isSecret"), Some(&json!(false)));
                let pem = key.get("value").and_then(Value::as_str).unwrap_or_default();
                assert!(pem.starts_with("-----BEGIN PUBLIC KEY-----"));
                assert!(get("PublicKey").is_some());
                assert!(get("PrivateKey").is_none());
            }
            if matches!(code.as_str(), "onepay" | "neompay") {
                assert!(get("certificate").is_some(), "{code} certificate");
                assert!(get("privateKey").is_some(), "{code} private key");
            }
            if code == "moamalat" {
                assert!(get("MID").is_some());
            }
            if code == "tlync" {
                assert!(get("store_id").is_some());
            }
        }
        let audit_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE action = 'SANDBOX_PROVIDERS_PROVISIONED'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(audit_rows, 1, "one provisioning audit row");

        let first_counts = table_counts(&pool).await;
        let first_credential_markers: Vec<(String, Value, chrono::NaiveDateTime)> = sqlx::query_as(
            "SELECT g.code, c.entries_ciphertext, c.updated_at FROM credential_sets c \
             JOIN gateways g ON g.id = c.gateway_id ORDER BY g.code",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let first_versions: Vec<(String, Uuid, String)> = sqlx::query_as(
            "SELECT g.code, v.id, v.content_hash FROM gateway_versions v \
             JOIN gateways g ON g.id = v.gateway_id ORDER BY g.code",
        )
        .fetch_all(&pool)
        .await
        .unwrap();

        // Second run: unchanged, no re-issuance, no version/row churn.
        let second = seed_sandbox_providers(&pool, &options)
            .await
            .map_err(|error| format!("second sandbox seed: {error}"))?;
        assert_eq!(second.created, 0, "{second:?}");
        assert_eq!(second.updated, 0, "{second:?}");
        assert_eq!(second.unchanged, 20, "{second:?}");
        assert_eq!(second.credentials_created, 0);
        assert_eq!(second.credentials_updated, 0);
        assert_eq!(second.credentials_unchanged, 20);
        assert_eq!(stub.issued.load(Ordering::SeqCst), 20, "no second issuance");
        assert_eq!(
            table_counts(&pool).await,
            first_counts,
            "row counts must not change"
        );
        let second_credential_markers: Vec<(String, Value, chrono::NaiveDateTime)> =
            sqlx::query_as(
                "SELECT g.code, c.entries_ciphertext, c.updated_at FROM credential_sets c \
                 JOIN gateways g ON g.id = c.gateway_id ORDER BY g.code",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(
            second_credential_markers, first_credential_markers,
            "credential ciphertext/updated_at churned on rerun"
        );
        let second_versions: Vec<(String, Uuid, String)> = sqlx::query_as(
            "SELECT g.code, v.id, v.content_hash FROM gateway_versions v \
             JOIN gateways g ON g.id = v.gateway_id ORDER BY g.code",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            second_versions, first_versions,
            "gateway versions changed on rerun"
        );
        let audit_rows_after_second: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE action = 'SANDBOX_PROVIDERS_PROVISIONED'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            audit_rows_after_second, 1,
            "unchanged rerun writes no audit row"
        );

        // Operator state preservation: suspend a gateway, retune its route, block its rail.
        sqlx::query("UPDATE gateways SET status = 'SUSPENDED' WHERE code = 'edfali'")
            .execute(&pool)
            .await
            .unwrap();
        let edfali_route: Uuid = sqlx::query_scalar(
            "SELECT r.id FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id \
             WHERE g.code = 'edfali' LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE rail_routes SET priority = 99, status = 'PAUSED', \
             cost_model = '{\"custom\":true}'::jsonb, scope = '{\"merchant_ids\":[\"m1\"]}'::jsonb \
             WHERE id = $1",
        )
        .bind(edfali_route)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE rails SET blocked = true, help_guide_json = '{\"custom\":true}'::jsonb \
             WHERE code = 'edfali'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let third = seed_sandbox_providers(&pool, &options)
            .await
            .map_err(|error| format!("third sandbox seed: {error}"))?;
        assert_eq!(third.created, 0);
        assert_eq!(third.credentials_updated, 0);
        assert_eq!(third.credentials_created, 0);
        let status: String =
            sqlx::query_scalar("SELECT status::text FROM gateways WHERE code = 'edfali'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            status, "SUSPENDED",
            "suspended gateway must not be reactivated"
        );
        let route: (i32, String, Value, Value) = sqlx::query_as(
            "SELECT priority, status::text, cost_model, scope FROM rail_routes WHERE id = $1",
        )
        .bind(edfali_route)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(route.0, 99);
        assert_eq!(route.1, "PAUSED");
        assert_eq!(route.2, json!({"custom": true}));
        assert_eq!(route.3, json!({"merchant_ids": ["m1"]}));
        let rail: (bool, Value) =
            sqlx::query_as("SELECT blocked, help_guide_json FROM rails WHERE code = 'edfali'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(rail.0, "blocked rail must stay blocked");
        assert_eq!(rail.1, json!({"custom": true}));
        Ok(())
    }
    .await;
    drop_temp_database(db, &base_url).await;
    result.expect("scenario A");

    // ------------------------------------------------------------------
    // Scenario B: official collision skip, Live refusal and base credential safety.
    // ------------------------------------------------------------------
    let live_db = create_temp_database(&base_url)
        .await
        .expect("fresh migrated database for Live base-seed check");
    let live_pool = live_db.pool.clone();
    let result_live: Result<(), String> = async {
        // Switch the plane row to LIVE before base seeding; base seed must still seed no
        // emulated/placeholder provider rows or credentials.
        sqlx::query(
            "UPDATE system_execution_plane SET plane = 'LIVE', allow_fake_rails = false WHERE id = 1",
        )
        .execute(&live_pool)
        .await
        .map_err(|error| format!("set LIVE plane: {error}"))?;
        seed_base(&live_pool, &SeedOptions::default())
            .await
            .map_err(|error| format!("Live base seed: {error}"))?;
        let gateway_count: i64 = sqlx::query_scalar("SELECT count(*) FROM gateways")
            .fetch_one(&live_pool)
            .await
            .unwrap();
        let credential_count: i64 = sqlx::query_scalar("SELECT count(*) FROM credential_sets")
            .fetch_one(&live_pool)
            .await
            .unwrap();
        assert_eq!(gateway_count, 0, "Live base seed must not create provider gateways");
        assert_eq!(credential_count, 0, "Live base seed must not create credentials");
        let refused = seed_sandbox_providers(&live_pool, &options_for(&live_db.name, &stub)).await;
        let error = refused.expect_err("sandbox-providers must refuse LIVE");
        assert!(
            error.to_string().contains("SANDBOX execution plane"),
            "unexpected error: {error}"
        );
        let gateway_count_after: i64 = sqlx::query_scalar("SELECT count(*) FROM gateways")
            .fetch_one(&live_pool)
            .await
            .unwrap();
        assert_eq!(gateway_count_after, 0, "refused Live seed mutated rows");
        Ok(())
    }
    .await;
    drop_temp_database(live_db, &base_url).await;
    result_live.expect("scenario B Live refusal");

    let collision_db = create_temp_database(&base_url)
        .await
        .expect("fresh migrated database for collision check");
    let collision_pool = collision_db.pool.clone();
    let result_collision: Result<(), String> = async {
        stamp_plane(&collision_pool, "SANDBOX", true).await?;
        seed_base(&collision_pool, &SeedOptions::default())
            .await
            .map_err(|error| format!("collision base seed: {error}"))?;
        // An official integration already uses the gateway code `libyana`.
        sqlx::query(
            "INSERT INTO gateways (id, updated_at, code, name, operator, country, aliases, kind, \
                status, verification_state, risk_class, provider_family, provider_source, \
                provider_environment, provenance) \
             VALUES ($1, now(), 'libyana', 'Operator Official Libyana', 'Libyana Official', 'LY', \
                '[]'::jsonb, 'DIRECT'::\"GatewayKind\", 'LIVE'::\"GatewayStatus\", \
                'VERIFIED'::\"GatewayVerificationState\", 'NORMAL'::\"GatewayRiskClass\", \
                'libyana', 'OFFICIAL_PROVIDER'::\"ProviderSource\", \
                'SANDBOX'::\"ProviderEnvironment\", 'OPERATOR')",
        )
        .bind(Uuid::now_v7())
        .execute(&collision_pool)
        .await
        .map_err(|error| format!("insert official gateway: {error}"))?;
        let official_id: Uuid =
            sqlx::query_scalar("SELECT id FROM gateways WHERE code = 'libyana'")
                .fetch_one(&collision_pool)
                .await
                .unwrap();
        // Operator credential state (empty UNTESTED row) must never be promoted to VERIFIED.
        sqlx::query(
            "INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type, \
                external_merchant_id, settlement_target, entries_ciphertext, status) \
             VALUES ($1, now(), $2, 'SANDBOX'::\"GatewayEnvironmentType\", \
                'PLATFORM'::\"CredentialOwnerType\", 'PLATFORM', \
                'PLATFORM_CLEARING'::\"SettlementTarget\", '[]'::jsonb, \
                'UNTESTED'::\"CredentialStatus\")",
        )
        .bind(Uuid::now_v7())
        .bind(official_id)
        .execute(&collision_pool)
        .await
        .map_err(|error| format!("insert operator credential: {error}"))?;

        let summary =
            seed_sandbox_providers(&collision_pool, &options_for(&collision_db.name, &stub))
                .await
                .map_err(|error| format!("collision seed: {error}"))?;
        assert_eq!(summary.providers, 19, "{summary:?}");
        assert_eq!(summary.created, 19, "{summary:?}");
        assert_eq!(summary.skipped, 1, "{summary:?}");
        assert!(
            summary
                .collisions
                .iter()
                .any(|entry| entry.contains("libyana")),
            "{:?}",
            summary.collisions
        );
        assert_eq!(
            stub.issued.load(Ordering::SeqCst),
            39,
            "19 new credentials issued"
        );
        let official: (String, String, String, String) = sqlx::query_as(
            "SELECT name, provider_source::text, provider_environment::text, provenance \
             FROM gateways WHERE code = 'libyana'",
        )
        .fetch_one(&collision_pool)
        .await
        .unwrap();
        assert_eq!(
            official.0, "Operator Official Libyana",
            "official gateway was rewritten"
        );
        assert_eq!(official.1, "OFFICIAL_PROVIDER");
        assert_eq!(official.2, "SANDBOX");
        assert_eq!(official.3, "OPERATOR");
        let official_credentials: i64 =
            sqlx::query_scalar("SELECT count(*) FROM credential_sets WHERE gateway_id = $1")
                .bind(official_id)
                .fetch_one(&collision_pool)
                .await
                .unwrap();
        assert_eq!(
            official_credentials, 1,
            "no extra credential set for official gateway"
        );

        // `seed_platform_credential_sets` never promotes an empty operator credential set.
        let changed = seed_platform_credential_sets(&collision_pool)
            .await
            .map_err(|error| format!("platform credential helper: {error}"))?;
        assert_eq!(changed, 0);
        let (status, entries): (String, Value) = sqlx::query_as(
            "SELECT status::text, entries_ciphertext FROM credential_sets WHERE gateway_id = $1",
        )
        .bind(official_id)
        .fetch_one(&collision_pool)
        .await
        .unwrap();
        assert_eq!(status, "UNTESTED");
        assert_eq!(entries, json!([]));
        // Also make sure all 19 emulated credentials remain VERIFIED and non-empty.
        let unverified_emulated: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id \
             WHERE g.provider_source = 'EMULATED_FAKE_RAILS' \
               AND (c.status <> 'VERIFIED' OR c.entries_ciphertext = '[]'::jsonb)",
        )
        .fetch_one(&collision_pool)
        .await
        .unwrap();
        assert_eq!(unverified_emulated, 0);
        // No gateway/rail provisioning attached to the code-colliding provider.
        let libyana_emulated_rails: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id \
             WHERE g.code = 'libyana' AND g.provider_source = 'EMULATED_FAKE_RAILS'",
        )
        .fetch_one(&collision_pool)
        .await
        .unwrap();
        assert_eq!(libyana_emulated_rails, 0);
        Ok(())
    }
    .await;
    drop_temp_database(collision_db, &base_url).await;
    result_collision.expect("scenario C collision/credential safety");
}

#[tokio::test]
async fn testing_live_providers_seed_all_twenty_families_in_live_plane_with_guards() {
    let base_url = database_url();
    if !reachable(&base_url).await {
        if require_db_tests() {
            panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {base_url}");
        }
        return;
    }
    std::env::set_var("KMS_MASTER_KEY", base64_master_key());
    let stub = StubFakeRails::start().await;
    let db = create_temp_database(&base_url)
        .await
        .expect("fresh migrated database for testing-Live provider seed");
    let pool = db.pool.clone();
    let result: Result<(), String> = async {
        stamp_plane(&pool, "LIVE", true).await?;
        seed_base(&pool, &SeedOptions::default())
            .await
            .map_err(|error| format!("Live base seed: {error}"))?;
        let options = options_for(&db.name, &stub);
        let live_policy = |attested: bool| pg_provider_policy::PolicyContext {
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Development,
            testing_server_attested: attested,
            allow_official_sandbox_on_live: false,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
        };
        // Guards: no attestation, production policy, expected DB-name mismatch, allow_fake_rails=false.
        let refused = seed_testing_live_providers(&pool, &options, &live_policy(false)).await;
        assert!(refused.is_err(), "unattested Live seed must be refused");
        let production = pg_provider_policy::PolicyContext {
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Production,
            testing_server_attested: true,
            allow_official_sandbox_on_live: false,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
        };
        assert!(
            seed_testing_live_providers(&pool, &options, &production)
                .await
                .is_err(),
            "production Live seed must be refused"
        );
        let mut wrong_name = options.clone();
        wrong_name.target_db_name = Some("wrong_database".to_owned());
        assert!(
            seed_testing_live_providers(&pool, &wrong_name, &live_policy(true))
                .await
                .is_err(),
            "database name mismatch must be refused"
        );
        stamp_plane(&pool, "LIVE", false).await?;
        assert!(
            seed_testing_live_providers(&pool, &options, &live_policy(true))
                .await
                .is_err(),
            "allow_fake_rails=false must be refused"
        );
        let mut safety = core_rs::synthetic_seed::config::SafetyConfig {
            testing_server: true,
            fake_rails_enabled: true,
            fake_rails_public_base_url: Some(stub.base_url.clone()),
            node_env_production: false,
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Development,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
            fake_rails_allowed_hosts: vec!["127.0.0.1".to_owned()],
            fake_rails_seeder_token: Some("test-token".to_owned()),
            live_handshake: false,
        };
        let flag_error = core_rs::synthetic_seed::safety::assert_database_plane(&pool, &safety)
            .await
            .expect_err("synthetic seed must refuse allow_fake_rails=false on Live");
        assert!(
            flag_error
                .to_string()
                .contains("SEEDER_BLOCKED_DATABASE_PLANE_FLAGS"),
            "{flag_error}"
        );
        safety.execution_plane = pg_provider_policy::ExecutionPlane::Sandbox;
        let plane_error = core_rs::synthetic_seed::safety::assert_database_plane(&pool, &safety)
            .await
            .expect_err("synthetic seed must refuse a process/database plane mismatch");
        assert!(
            plane_error
                .to_string()
                .contains("SEEDER_BLOCKED_DATABASE_PLANE:"),
            "{plane_error}"
        );
        safety.execution_plane = pg_provider_policy::ExecutionPlane::Live;
        stamp_plane(&pool, "LIVE", true).await?;
        let gateways_before: i64 = sqlx::query_scalar("SELECT count(*) FROM gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(gateways_before, 0, "failed guards must not write gateways");

        let first = seed_testing_live_providers(&pool, &options, &live_policy(true))
            .await
            .map_err(|error| format!("testing-Live provider seed: {error}"))?;
        assert_eq!(first.providers, 20, "{first:?}");
        assert_eq!(first.created, 20, "{first:?}");
        assert_eq!(first.gateways, 20);
        assert_eq!(first.rails, 20);
        assert_eq!(first.routes, 20);
        assert_eq!(first.versions, 20);
        assert_eq!(first.credentials_created, 20);
        assert_eq!(first.credential_checks, 20);
        assert!(first.collisions.is_empty(), "{:?}", first.collisions);
        assert_eq!(stub.issued.load(Ordering::SeqCst), 20);
        {
            let planes = stub.issued_planes.lock().expect("issued planes");
            assert_eq!(planes.len(), 20);
            assert!(
                planes.iter().all(|plane| plane == "LIVE|LIVE"),
                "{planes:?}"
            );
            let checked = stub.checked_planes.lock().expect("checked planes");
            assert!(!checked.is_empty());
            assert!(checked.iter().all(|plane| plane == "LIVE"), "{checked:?}");
        }
        let families: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT code, provider_source::text, provider_environment::text FROM gateways ORDER BY code",
        )
        .fetch_all(&pool)
        .await
        .map_err(|error| format!("gateways: {error}"))?;
        assert_eq!(families.len(), 20);
        assert!(families
            .iter()
            .all(|(_, source, env)| source == "EMULATED_FAKE_RAILS" && env == "EMULATOR"));
        let non_live_envs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM gateway_environments WHERE env <> 'LIVE'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(non_live_envs, 0);
        let non_live_credentials: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM credential_sets WHERE env <> 'LIVE' OR status <> 'VERIFIED'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(non_live_credentials, 0);
        let non_live_channels: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM confirmation_channels WHERE execution_plane <> 'LIVE'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(non_live_channels, 0);
        let routes_mismatch: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rail_routes WHERE provider_source <> 'EMULATED_FAKE_RAILS' OR provider_environment <> 'EMULATOR'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(routes_mismatch, 0);
        let audit_rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT action, entity_type, entity_id FROM audit_log WHERE action = 'TESTING_LIVE_EMULATOR_PROVIDERS_PROVISIONED'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(audit_rows.len(), 1, "{audit_rows:?}");
        assert_eq!(
            (audit_rows[0].1.as_str(), audit_rows[0].2.as_str()),
            ("TESTING_LIVE_EMULATOR_PROVIDERS", "LIVE")
        );

        // Synthetic seeder references load the emulated Live baseline and pass its pre-flight.
        let refs = core_rs::synthetic_seed::context::load_references(&pool)
            .await
            .map_err(|error| format!("load references: {error}"))?;
        assert_eq!(refs.gateways.len(), 20);
        assert_eq!(refs.routes.len(), 20);
        assert_eq!(refs.credentials.len(), 20);
        core_rs::synthetic_seed::context::require_synthetic_baseline(&refs, "LIVE")
            .map_err(|error| format!("baseline: {error}"))?;
        let safety = core_rs::synthetic_seed::config::SafetyConfig {
            testing_server: true,
            fake_rails_enabled: true,
            fake_rails_public_base_url: Some(stub.base_url.clone()),
            node_env_production: false,
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Test,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
            fake_rails_allowed_hosts: vec!["127.0.0.1".to_owned()],
            fake_rails_seeder_token: Some("test-token".to_owned()),
            live_handshake: false,
        };
        core_rs::synthetic_seed::safety::assert_database_plane(&pool, &safety)
            .await
            .map_err(|error| format!("safety plane: {error}"))?;
        core_rs::synthetic_seed::safety::assert_gateway_hosts(&pool, &safety)
            .await
            .map_err(|error| format!("safety hosts: {error}"))?;

        let second = seed_testing_live_providers(&pool, &options, &live_policy(true))
            .await
            .map_err(|error| format!("second testing-Live provider seed: {error}"))?;
        assert_eq!(second.unchanged, 20, "{second:?}");
        assert_eq!(second.credentials_created, 0);
        assert_eq!(second.credentials_unchanged, 20);
        assert_eq!(second.credentials_updated, 0);
        assert_eq!(stub.issued.load(Ordering::SeqCst), 20);
        Ok(())
    }
    .await;
    drop_temp_database(db, &base_url).await;
    result.expect("testing-Live provider seed scenario");
}
