//! One object-storage store selector for every request path.
//!
//! Port of `core-back/lib/objectStorageSdk/blobStore.ts` `createBlobStore` / `createBlobStoreFromEnv`.
//!
//! Before this module each upload and download route carried its own copy of the selection, and
//! every copy fell back to `OBJECT_STORAGE_ROOT_DIR` (or `/tmp/pg-object-storage-dev`) when
//! `OBJECT_STORAGE_DAEMON_URL` was absent — including on a production or multi-node core. A node
//! that lost its vault therefore wrote KYB evidence, report bundles, dispute attachments and
//! reconciliation statements to its own disk, where no other core node and no backup could see
//! them, and read back nothing that another node had written.
//!
//! The selection is now identical everywhere and it fails closed:
//!
//! | `OBJECT_STORAGE_DAEMON_URL` | `CLUSTER_CORE_NODE_COUNT` | `NODE_ENV` | store |
//! | :-- | :-- | :-- | :-- |
//! | set | any | any | [`RemoteMtlsBlobStore`] over mTLS |
//! | unset | > 1 | any | refused (`OBJECT_STORAGE_DAEMON_URL_REQUIRED`) |
//! | unset | 1 | `production` | refused (`OBJECT_STORAGE_DAEMON_URL is not configured`) |
//! | unset | 1 | `development` / `test` / unset | [`FsBlobStore`] under `OBJECT_STORAGE_ROOT_DIR` |
//!
//! A production daemon URL must be `https://` unless `OBJECT_STORAGE_ALLOW_INSECURE_HTTP` is set,
//! exactly like the TS guard. The daemon URL and the TLS material are never logged and never
//! echoed in a response: every refusal below is a constant string.

#![forbid(unsafe_code)]

use std::sync::Arc;

use pg_objstore::plane::{plane_env_name, ExecutionPlane};
use pg_objstore::{BlobStore, FsBlobStore, RemoteMtlsBlobStore, RemoteTlsConfig};

/// The TS `FsBlobStore` fallback root for a single-process development core.
pub const DEV_ROOT: &str = "/tmp/pg-object-storage-dev";

/// `UnavailableBlobStore`'s detail (`blobStore.ts:463`). Also the message the pre-guard merchant
/// upload path answered with, so a production refusal keeps that body.
pub const NOT_CONFIGURED: &str = "OBJECT_STORAGE_DAEMON_URL is not configured";

/// `BlobStoreUnavailableError` (`blobStore.ts:468-470`).
pub const NOT_CONFIGURED_REMEDY: &str = "OBJECT_STORAGE_DAEMON_URL is not configured. Configure \
OBJECT_STORAGE_NODE / OBJECT_STORAGE_DAEMON_URL so every core node and the backup daemon share the \
vault.";

/// `createBlobStore`'s multi-node refusal (`blobStore.ts:531-533`).
pub const MULTI_NODE_REQUIRED: &str = "OBJECT_STORAGE_DAEMON_URL_REQUIRED: Shared storage is \
mandatory. Refusing to store blobs on a core node local disk in multi-node mode. Please configure \
OBJECT_STORAGE_NODE in deploy/deploy.env so all services read and write to the shared storage \
server.";

/// `createBlobStore`'s production plaintext refusal (`blobStore.ts:513-514`).
pub const INSECURE_HTTP_FORBIDDEN: &str =
    "OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN: the shared vault \
must use mTLS in production. Set OBJECT_STORAGE_ALLOW_INSECURE_HTTP=true only for an explicitly \
isolated local test deployment.";

/// The default daemon request timeout (`RemoteMtlsBlobStore` 30 s).
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// `NODE_ENV`, reduced to the three cases the selection cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeEnvironment {
    /// `NODE_ENV` unset or any value other than `production`/`test`.
    Development,
    /// `NODE_ENV=test`: a local vault is allowed (the unit-test path).
    Test,
    /// `NODE_ENV=production`: a local vault is refused.
    Production,
}

/// `nodeEnvironment`: the exact lowercase TS comparison, with `test` named explicitly so a
/// test-only run can never be mistaken for production.
#[must_use]
pub fn node_environment(raw: Option<&str>) -> NodeEnvironment {
    match raw.map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("production") => NodeEnvironment::Production,
        Some(value) if value.eq_ignore_ascii_case("test") => NodeEnvironment::Test,
        _ => NodeEnvironment::Development,
    }
}

/// The `OBJECT_STORAGE_*` (and deployment) inputs of one selection.
///
/// Every field is public so a route or a unit test can pass an explicit snapshot instead of
/// mutating the process environment (the tests share one process).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobStoreSettings {
    pub daemon_url: Option<String>,
    pub ca_cert_path: Option<String>,
    pub client_cert_path: Option<String>,
    pub client_key_path: Option<String>,
    pub timeout_ms: u64,
    pub root_dir: Option<String>,
    pub node_env: Option<String>,
    /// `CLUSTER_CORE_NODE_COUNT` (`createBlobStoreFromEnv`), or the legacy `CORE_NODE_COUNT`.
    pub core_node_count: u64,
    pub allow_insecure_http: bool,
}

impl Default for BlobStoreSettings {
    fn default() -> Self {
        Self {
            daemon_url: None,
            ca_cert_path: None,
            client_cert_path: None,
            client_key_path: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            root_dir: None,
            node_env: None,
            core_node_count: 1,
            allow_insecure_http: false,
        }
    }
}

impl BlobStoreSettings {
    /// `createBlobStoreFromEnv()`: read the process environment once per request path.
    #[must_use]
    pub fn from_process_env() -> Self {
        Self {
            daemon_url: env_trimmed("OBJECT_STORAGE_DAEMON_URL"),
            ca_cert_path: env_trimmed("OBJECT_STORAGE_TLS_CA_PATH"),
            client_cert_path: env_trimmed("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"),
            client_key_path: env_trimmed("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH"),
            timeout_ms: env_positive_u64("OBJECT_STORAGE_DAEMON_TIMEOUT_MS")
                .unwrap_or(DEFAULT_TIMEOUT_MS),
            root_dir: env_trimmed("OBJECT_STORAGE_ROOT_DIR"),
            node_env: env_trimmed("NODE_ENV"),
            core_node_count: env_positive_u64("CLUSTER_CORE_NODE_COUNT")
                .or_else(|| env_positive_u64("CORE_NODE_COUNT"))
                .unwrap_or(1),
            allow_insecure_http: env_flag("OBJECT_STORAGE_ALLOW_INSECURE_HTTP"),
        }
    }
}

/// Why a store could not be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobStoreRefusal {
    /// Production single node without a daemon URL (`UnavailableBlobStore`).
    NotConfigured,
    /// Multi-node core without a daemon URL (`createBlobStore` throws).
    MultiNode,
    /// A production plaintext daemon URL without the explicit opt-in.
    InsecureHttp,
    /// The daemon client or the local vault could not be opened (URL/TLS/certificate/disk).
    Misconfigured,
}

/// The deterministic refusal of a store selection.
///
/// The message is a constant or a TLS/URL build error; it never contains the daemon URL with
/// credentials, a key or blob bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobStoreUnavailable {
    refusal: BlobStoreRefusal,
    message: String,
}

impl BlobStoreUnavailable {
    #[must_use]
    pub fn new(refusal: BlobStoreRefusal, message: impl Into<String>) -> Self {
        Self {
            refusal,
            message: message.into(),
        }
    }

    /// `new UnavailableBlobStore('OBJECT_STORAGE_DAEMON_URL is not configured')`.
    #[must_use]
    pub fn not_configured() -> Self {
        Self::new(BlobStoreRefusal::NotConfigured, NOT_CONFIGURED_REMEDY)
    }

    #[must_use]
    pub fn refusal(&self) -> BlobStoreRefusal {
        self.refusal
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The production single-node case, whose routes answer a stable
    /// `OBJECT_STORAGE_DAEMON_URL is not configured` body.
    #[must_use]
    pub fn is_not_configured(&self) -> bool {
        self.refusal == BlobStoreRefusal::NotConfigured
    }
}

impl std::fmt::Display for BlobStoreUnavailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BlobStoreUnavailable {}

/// What [`plan`] decided, before any I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlobStorePlan {
    /// The shared vault over mTLS.
    Remote { url: String },
    /// A single-process development/test directory.
    Local { root: String },
    /// Production single node without a daemon URL: refused.
    Unavailable,
    /// Any other refusal (multi-node, plaintext daemon, configuration).
    Refused {
        refusal: BlobStoreRefusal,
        message: String,
    },
}

/// `createBlobStore`: the store this process must use.
///
/// Pure: it reads only the supplied settings, so the precedence is unit-tested without touching
/// the process environment or the filesystem.
#[must_use]
pub fn plan(settings: &BlobStoreSettings) -> BlobStorePlan {
    if let Some(url) = trimmed(&settings.daemon_url) {
        let plaintext = url
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"));
        if node_environment(settings.node_env.as_deref()) == NodeEnvironment::Production
            && plaintext
            && !settings.allow_insecure_http
        {
            return BlobStorePlan::Refused {
                refusal: BlobStoreRefusal::InsecureHttp,
                message: INSECURE_HTTP_FORBIDDEN.to_owned(),
            };
        }
        return BlobStorePlan::Remote {
            url: url.to_owned(),
        };
    }
    // HARD GUARD: a multi-node core must never write to its own disk.
    if settings.core_node_count > 1 {
        return BlobStorePlan::Refused {
            refusal: BlobStoreRefusal::MultiNode,
            message: MULTI_NODE_REQUIRED.to_owned(),
        };
    }
    // A single-node production process stays bootable but refuses every storage operation.
    if node_environment(settings.node_env.as_deref()) == NodeEnvironment::Production {
        return BlobStorePlan::Unavailable;
    }

    // Allowed ONLY for single-process local development / unit tests.
    BlobStorePlan::Local {
        root: trimmed(&settings.root_dir).unwrap_or(DEV_ROOT).to_owned(),
    }
}

/// The opened store, keeping the concrete driver (the report/finance staging paths wrap it in a
/// local enum, and a test injects an [`FsBlobStore`] directly).
#[derive(Debug, Clone)]
pub enum ConfiguredStore {
    Remote(RemoteMtlsBlobStore),
    Local(FsBlobStore),
}

impl ConfiguredStore {
    #[must_use]
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote(_))
    }

    /// Erase the driver for a call site that only needs the [`BlobStore`] trait.
    #[must_use]
    pub fn into_arc(self) -> Arc<dyn BlobStore> {
        match self {
            Self::Remote(store) => Arc::new(store),
            Self::Local(store) => Arc::new(store),
        }
    }
}

/// The execution plane this process must use for its vault namespace.
#[must_use]
pub fn current_plane() -> ExecutionPlane {
    ExecutionPlane::from_env()
}

/// Apply optional per-plane environment overrides (`OBJECT_STORAGE_<PLANE>_DAEMON_URL`,
/// `_ROOT_DIR`, `_TLS_*`, `_ALLOW_INSECURE_HTTP`) over the caller's settings. Callers such as the
/// worker runtime still build `BlobStoreSettings` from the shared keys, so the override is applied
/// here for every `open_with` path.
#[must_use]
pub fn apply_plane_env_overrides(
    settings: &BlobStoreSettings,
    plane: ExecutionPlane,
) -> BlobStoreSettings {
    let mut out = settings.clone();
    if let Some(value) = env_trimmed(&plane_env_name("OBJECT_STORAGE", plane, "DAEMON_URL")) {
        out.daemon_url = Some(value);
    }
    if let Some(value) = env_trimmed(&plane_env_name("OBJECT_STORAGE", plane, "ROOT_DIR")) {
        out.root_dir = Some(value);
    }
    if let Some(value) = env_trimmed(&plane_env_name("OBJECT_STORAGE", plane, "TLS_CA_PATH")) {
        out.ca_cert_path = Some(value);
    }
    if let Some(value) = env_trimmed(&plane_env_name(
        "OBJECT_STORAGE",
        plane,
        "TLS_CLIENT_CERT_PATH",
    )) {
        out.client_cert_path = Some(value);
    }
    if let Some(value) = env_trimmed(&plane_env_name(
        "OBJECT_STORAGE",
        plane,
        "TLS_CLIENT_KEY_PATH",
    )) {
        out.client_key_path = Some(value);
    }
    let key = plane_env_name("OBJECT_STORAGE", plane, "ALLOW_INSECURE_HTTP");
    if let Ok(value) = std::env::var(&key) {
        out.allow_insecure_http = matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    out
}

/// Open the store [`plan`] selected for one explicit execution plane.
///
/// # Errors
/// [`BlobStoreUnavailable`] for a production or multi-node core without a daemon URL, a production
/// plaintext daemon URL, or a daemon client / local vault that could not be opened.
pub async fn open_with_plane(
    settings: &BlobStoreSettings,
    plane: ExecutionPlane,
) -> Result<ConfiguredStore, BlobStoreUnavailable> {
    let settings = apply_plane_env_overrides(settings, plane);
    match plan(&settings) {
        BlobStorePlan::Remote { url } => {
            let store = remote_store(&settings, &url, plane)?;
            Ok(ConfiguredStore::Remote(store))
        }
        BlobStorePlan::Local { root } => match FsBlobStore::new_for_plane(root, plane).await {
            Ok(store) => Ok(ConfiguredStore::Local(store)),
            Err(error) => Err(BlobStoreUnavailable::new(
                BlobStoreRefusal::Misconfigured,
                format!("the local object-storage vault could not be opened: {error}"),
            )),
        },
        BlobStorePlan::Unavailable => Err(BlobStoreUnavailable::not_configured()),
        BlobStorePlan::Refused { refusal, message } => {
            Err(BlobStoreUnavailable::new(refusal, message))
        }
    }
}

/// Open the store [`plan`] selected for this process's execution plane, or explain why it is
/// unavailable.
///
/// # Errors
/// [`BlobStoreUnavailable`] for a production or multi-node core without a daemon URL, a production
/// plaintext daemon URL, or a daemon client / local vault that could not be opened.
pub async fn open_with(
    settings: &BlobStoreSettings,
) -> Result<ConfiguredStore, BlobStoreUnavailable> {
    open_with_plane(settings, current_plane()).await
}

/// [`open_with`] against the process environment.
///
/// # Errors
/// As [`open_with`].
pub async fn open_configured() -> Result<ConfiguredStore, BlobStoreUnavailable> {
    open_with(&BlobStoreSettings::from_process_env()).await
}

/// [`open_configured`] erased to the trait, for a route that only reads or writes blobs.
///
/// # Errors
/// As [`open_with`].
pub async fn configured_blob_store() -> Result<Arc<dyn BlobStore>, BlobStoreUnavailable> {
    open_configured().await.map(ConfiguredStore::into_arc)
}

fn remote_store(
    settings: &BlobStoreSettings,
    url: &str,
    plane: ExecutionPlane,
) -> Result<RemoteMtlsBlobStore, BlobStoreUnavailable> {
    let tls = RemoteTlsConfig {
        ca_cert_path: settings.ca_cert_path.clone(),
        client_cert_path: settings.client_cert_path.clone(),
        client_key_path: settings.client_key_path.clone(),
        timeout_ms: settings.timeout_ms,
    };
    let built = if settings.allow_insecure_http {
        RemoteMtlsBlobStore::new_for_plane_with_insecure_http(url, tls, plane)
    } else {
        RemoteMtlsBlobStore::new_for_plane(url, tls, plane)
    };
    built.map_err(|error| {
        BlobStoreUnavailable::new(BlobStoreRefusal::Misconfigured, error.to_string())
    })
}

fn trimmed(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn env_trimmed(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn env_positive_u64(key: &str) -> Option<u64> {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
}

fn env_flag(key: &str) -> bool {
    std::env::var(key).ok().is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_objstore::BucketTier;

    fn settings(daemon: Option<&str>, env: Option<&str>, nodes: u64) -> BlobStoreSettings {
        BlobStoreSettings {
            daemon_url: daemon.map(str::to_owned),
            node_env: env.map(str::to_owned),
            core_node_count: nodes,
            ..BlobStoreSettings::default()
        }
    }

    fn temp_root(name: &str) -> String {
        let unique = uuid::Uuid::new_v4();
        std::env::temp_dir()
            .join(format!("pg-objstore-select-{name}-{unique}"))
            .to_string_lossy()
            .into_owned()
    }

    #[tokio::test]
    async fn production_without_a_daemon_refuses_a_local_vault() {
        let configured = settings(None, Some("production"), 1);
        assert_eq!(plan(&configured), BlobStorePlan::Unavailable);
        let error = open_with(&configured).await.expect_err("must refuse");
        assert_eq!(error.refusal(), BlobStoreRefusal::NotConfigured);
        assert!(error.message().starts_with(NOT_CONFIGURED));
        assert!(error.is_not_configured());
    }

    #[tokio::test]
    async fn production_never_creates_the_local_root() {
        let root = temp_root("production");
        let mut configured = settings(None, Some("production"), 1);
        configured.root_dir = Some(root.clone());
        let error = open_with(&configured).await.expect_err("must refuse");
        assert_eq!(error.refusal(), BlobStoreRefusal::NotConfigured);
        assert!(!std::path::Path::new(&root).exists());
    }

    #[tokio::test]
    async fn multi_node_without_a_daemon_refuses_a_local_vault() {
        let configured = settings(None, Some("development"), 3);
        match plan(&configured) {
            BlobStorePlan::Refused { refusal, message } => {
                assert_eq!(refusal, BlobStoreRefusal::MultiNode);
                assert!(message.starts_with("OBJECT_STORAGE_DAEMON_URL_REQUIRED"));
            }
            other => panic!("multi-node must be refused, got {other:?}"),
        }
        let development = settings(None, Some("development"), 2);
        let error = open_with(&development).await.expect_err("must refuse");
        assert_eq!(error.refusal(), BlobStoreRefusal::MultiNode);
        // A multi-node production core is a multi-node refusal, not the unavailable store.
        let production = settings(None, Some("production"), 2);
        let error = open_with(&production).await.expect_err("must refuse");
        assert_eq!(error.refusal(), BlobStoreRefusal::MultiNode);
    }

    #[test]
    fn development_without_a_daemon_uses_the_configured_local_root() {
        let mut configured = settings(None, None, 1);
        configured.root_dir = Some("/srv/pg-object-storage-dev".to_owned());
        let expected = BlobStorePlan::Local {
            root: "/srv/pg-object-storage-dev".to_owned(),
        };
        assert_eq!(plan(&configured), expected);

        // `NODE_ENV=test` is a development value, not production.
        let test_env = settings(None, Some("test"), 1);
        let expected = BlobStorePlan::Local {
            root: DEV_ROOT.to_owned(),
        };
        assert_eq!(plan(&test_env), expected);

        // An empty root falls back to the documented development directory.
        let mut blank = settings(None, Some("development"), 1);
        blank.root_dir = Some("   ".to_owned());
        assert_eq!(plan(&blank), expected);
    }

    #[test]
    fn the_daemon_url_wins_over_a_local_root() {
        let mut configured = settings(Some("https://obj-1:4095"), Some("production"), 4);
        configured.root_dir = Some("/tmp/local-should-not-be-used".to_owned());
        let expected = BlobStorePlan::Remote {
            url: "https://obj-1:4095".to_owned(),
        };
        assert_eq!(plan(&configured), expected);
        // The same in development and with surrounding whitespace.
        let padded = settings(Some("  https://obj-1:4095  "), None, 1);
        assert_eq!(plan(&padded), expected);
    }

    #[test]
    fn production_refuses_a_plaintext_daemon_url_unless_allowed() {
        let insecure = settings(Some("http://10.10.14.10:4095"), Some("production"), 1);
        match plan(&insecure) {
            BlobStorePlan::Refused { refusal, message } => {
                assert_eq!(refusal, BlobStoreRefusal::InsecureHttp);
                assert!(message.starts_with("OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN"));
            }
            other => panic!("plaintext production must be refused, got {other:?}"),
        }
        let opted_in = BlobStoreSettings {
            allow_insecure_http: true,
            ..insecure
        };
        let expected = BlobStorePlan::Remote {
            url: "http://10.10.14.10:4095".to_owned(),
        };
        assert_eq!(plan(&opted_in), expected);
        // Development may use a plaintext daemon (the store still restricts it to loopback).
        let development = settings(Some("http://127.0.0.1:4095"), None, 1);
        assert!(matches!(plan(&development), BlobStorePlan::Remote { .. }));
    }

    #[tokio::test]
    async fn local_stores_are_plane_scoped_under_the_configured_root() {
        let root = temp_root("plane-scope");
        let mut configured = settings(None, Some("development"), 1);
        configured.root_dir = Some(root.clone());
        let live = open_with_plane(&configured, ExecutionPlane::Live)
            .await
            .expect("live store")
            .into_arc();
        let sandbox = open_with_plane(&configured, ExecutionPlane::Sandbox)
            .await
            .expect("sandbox store")
            .into_arc();
        live.put(BucketTier::Hot, "same/key.bin", b"live")
            .await
            .expect("live write");
        sandbox
            .put(BucketTier::Hot, "same/key.bin", b"sandbox")
            .await
            .expect("sandbox write");
        assert_eq!(
            live.read_bytes(BucketTier::Hot, "same/key.bin")
                .await
                .expect("live read"),
            b"live"
        );
        assert_eq!(
            sandbox
                .read_bytes(BucketTier::Hot, "same/key.bin")
                .await
                .expect("sandbox read"),
            b"sandbox"
        );
        assert!(std::path::Path::new(&root)
            .join("live/hot/same/key.bin")
            .is_file());
        assert!(std::path::Path::new(&root)
            .join("sandbox/hot/same/key.bin")
            .is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn the_selected_store_round_trips_a_development_blob() {
        let root = temp_root("round-trip");
        let mut configured = settings(None, Some("development"), 1);
        configured.root_dir = Some(root.clone());
        let store = open_with(&configured).await.expect("local store");
        assert!(!store.is_remote());
        let store = store.into_arc();
        let written = store.put(BucketTier::Hot, "check/evidence.bin", b"evidence");
        written.await.expect("write");
        let read = store.read_bytes(BucketTier::Hot, "check/evidence.bin");
        assert_eq!(read.await.expect("read"), b"evidence".to_vec());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_daemon_url_builds_the_remote_store_without_dialling() {
        // HTTP on loopback is the development daemon form a local test deployment uses.
        let configured = settings(Some("http://127.0.0.1:4095"), None, 1);
        let store = open_with(&configured).await.expect("remote store");
        assert!(store.is_remote());
        // A malformed URL is a configuration refusal, never a silent local fallback.
        let broken = settings(Some("not a url"), None, 1);
        let error = open_with(&broken).await.expect_err("no local fallback");
        assert_eq!(error.refusal(), BlobStoreRefusal::Misconfigured);
    }

    #[test]
    fn node_environment_names_test_explicitly() {
        assert_eq!(node_environment(None), NodeEnvironment::Development);
        assert_eq!(node_environment(Some("")), NodeEnvironment::Development);
        let development = node_environment(Some("development"));
        assert_eq!(development, NodeEnvironment::Development);
        assert_eq!(node_environment(Some("test")), NodeEnvironment::Test);
        let production = node_environment(Some(" Production "));
        assert_eq!(production, NodeEnvironment::Production);
    }
}
