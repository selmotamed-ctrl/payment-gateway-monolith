//! `object-storage-daemon-rs` — the shared object vault (P1 pilot).
//!
//! Routes and responses are the TS daemon's contract (chapter 2 §7). mTLS runs in ntex/rustls
//! with the internal CA; the peer certificate is read from ntex's `PeerCertDer` connection
//! metadata and authorized by CN **or** DNS SAN against `OBJECT_STORAGE_ALLOWED_CLIENT_CNS`.
//!
//! The router is a pure function over [`RouteRequest`] so every route is unit-testable without a
//! socket, matching the TS `handler(req, res)` shape.

#![forbid(unsafe_code)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use clap::{Parser, Subcommand};
use ntex::http::StatusCode;
use ntex::web::{self, App, HttpRequest, HttpResponse, HttpServer};
use ntex::{time::Seconds, SharedCfg};
use ntex_tls::PeerCertDer;
use pg_config::{Env, ObjectStorageDaemonConfig};
use pg_http::metrics::{HttpMetricsRegistry, LoopbackMetricsServer};
use pg_objstore::blob_store::{BlobListEntry, BlobStore, BucketTier, FsBlobStore, StorageError};
use pg_objstore::plane::ExecutionPlane;
use serde_json::json;
use tracing::{error, info, warn};

const DEFAULT_MAX_BODY_BYTES: usize = 8 * 1024 * 1024 * 1024;
const MAX_INITIAL_BODY_CAPACITY: usize = 64 * 1024;
const DAEMON_ERROR_FORBIDDEN: &str = "client certificate is not authorized";

#[derive(Parser, Debug)]
#[command(
    name = "object-storage-daemon-rs",
    version,
    about = "Shared object vault"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the mTLS/HTTP daemon.
    Serve,
    /// Verify the vault is readable and report object counts.
    Fsck {
        #[arg(long)]
        json: bool,
    },
}

/// Routing rules parsed from the daemon environment.
#[derive(Debug, Clone)]
struct PlaneRouting {
    /// Planes this daemon exposes (`OBJECT_STORAGE_PLANES`, else `OBJECT_STORAGE_PLANE` /
    /// `EXECUTION_PLANE`, else `LIVE`).
    allowed_planes: Vec<ExecutionPlane>,
    /// Plane addressed by a legacy `/v1/...` path when no `/v1/planes/{PLANE}` prefix is present.
    default_plane: ExecutionPlane,
    /// Optional mTLS identity -> allowed planes map (`OBJECT_STORAGE_CLIENT_PLANES`, e.g.
    /// `object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX;object-storage-client=LIVE,SANDBOX`).
    client_plane_acl: BTreeMap<String, Vec<ExecutionPlane>>,
}

impl PlaneRouting {
    fn parse(env: &Env) -> Result<Self, String> {
        let parse_plane = |raw: &str| -> Result<ExecutionPlane, String> {
            ExecutionPlane::parse(raw)
                .ok_or_else(|| format!("invalid execution plane '{raw}'; expected LIVE or SANDBOX"))
        };
        let mut allowed_planes: Vec<ExecutionPlane> = Vec::new();
        let explicit_list = env
            .get_non_empty("OBJECT_STORAGE_PLANES")
            .or_else(|| env.get_non_empty("OBJECT_STORAGE_ALLOWED_PLANES"));
        if let Some(raw) = explicit_list {
            for entry in raw
                .split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
            {
                let plane = parse_plane(entry)?;
                if !allowed_planes.contains(&plane) {
                    allowed_planes.push(plane);
                }
            }
            if allowed_planes.is_empty() {
                return Err("OBJECT_STORAGE_PLANES is empty".to_owned());
            }
        }
        let default_candidate = env
            .get_non_empty("OBJECT_STORAGE_PLANE")
            .or_else(|| env.get_non_empty("EXECUTION_PLANE"));
        let default_plane = match default_candidate {
            Some(raw) => parse_plane(&raw)?,
            None => allowed_planes
                .first()
                .copied()
                .unwrap_or(ExecutionPlane::Live),
        };
        if allowed_planes.is_empty() {
            allowed_planes.push(default_plane);
        }
        if !allowed_planes.contains(&default_plane) {
            return Err(format!(
                "default object-storage plane {} is not in OBJECT_STORAGE_PLANES",
                default_plane.as_str()
            ));
        }
        let mut client_plane_acl: BTreeMap<String, Vec<ExecutionPlane>> = BTreeMap::new();
        if let Some(raw) = env.get_non_empty("OBJECT_STORAGE_CLIENT_PLANES") {
            for mapping in raw
                .split(';')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
            {
                let Some((identity, planes_raw)) = mapping.split_once('=') else {
                    return Err(
                        "OBJECT_STORAGE_CLIENT_PLANES entries must be identity=LIVE[,SANDBOX]"
                            .to_owned(),
                    );
                };
                let identity = identity.trim();
                if identity.is_empty() {
                    return Err(
                        "OBJECT_STORAGE_CLIENT_PLANES contains an empty identity".to_owned()
                    );
                }
                let mut planes = Vec::new();
                for entry in planes_raw
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                {
                    let plane = parse_plane(entry)?;
                    if !planes.contains(&plane) {
                        planes.push(plane);
                    }
                }
                if planes.is_empty() {
                    return Err(format!(
                        "OBJECT_STORAGE_CLIENT_PLANES entry {identity} names no plane"
                    ));
                }
                for plane in &planes {
                    if !allowed_planes.contains(plane) {
                        return Err(format!(
                            "OBJECT_STORAGE_CLIENT_PLANES entry {identity} references disabled plane {}",
                            plane.as_str()
                        ));
                    }
                }
                client_plane_acl.insert(identity.to_owned(), planes);
            }
        }
        Ok(Self {
            allowed_planes,
            default_plane,
            client_plane_acl,
        })
    }
}

#[derive(Clone)]
struct DaemonState {
    /// One physically isolated store per enabled plane (`<root>/live`, `<root>/sandbox`).
    stores: BTreeMap<ExecutionPlane, Arc<FsBlobStore>>,
    default_plane: ExecutionPlane,
    client_plane_acl: BTreeMap<String, Vec<ExecutionPlane>>,
    allowed_client_cns: Vec<String>,
    require_mtls: bool,
    /// S-OPS-02: `Some` only when `METRICS_BIND` is configured; request observation is then live.
    metrics: Option<Arc<HttpMetricsRegistry>>,
}

impl DaemonState {
    fn store(&self, plane: ExecutionPlane) -> Option<&Arc<FsBlobStore>> {
        self.stores.get(&plane)
    }

    /// Whether a verified peer identity may address `plane`.
    ///
    /// A single-plane daemon keeps the legacy behaviour (any allowed client CA identity may use
    /// that plane). A multi-plane daemon requires an explicit `OBJECT_STORAGE_CLIENT_PLANES`
    /// mapping for the presented CN/SAN and fails closed when no mapping matches.
    fn identity_allowed_for_plane(
        &self,
        identity: &pg_mtls::PeerIdentity,
        plane: ExecutionPlane,
    ) -> bool {
        if self.stores.len() <= 1 && self.client_plane_acl.is_empty() {
            return self.stores.contains_key(&plane);
        }
        let mapped = identity
            .common_names
            .iter()
            .chain(identity.dns_names.iter())
            .filter_map(|name| self.client_plane_acl.get(name))
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        if mapped.is_empty() {
            return self.stores.len() <= 1;
        }
        mapped.contains(&plane) && self.stores.contains_key(&plane)
    }
}

struct RouteRequest {
    method: String,
    path: String,
    query: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
    /// Set for streaming PUTs: the request body has been spooled to this file.
    body_file: Option<std::path::PathBuf>,
    body_sha256: Option<String>,
    /// Execution plane resolved from `/v1/planes/{PLANE}/...` or the daemon default.
    plane: ExecutionPlane,
}

impl RouteRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

struct RouteResponse {
    status: StatusCode,
    content_type: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RouteResponse {
    fn json(status: StatusCode, value: serde_json::Value) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            headers: Vec::new(),
            body: value.to_string().into_bytes(),
        }
    }

    fn daemon_error(status: StatusCode, code: &str, message: &str) -> Self {
        Self::json(status, json!({"error": {"code": code, "message": message}}))
    }

    fn into_http(self) -> HttpResponse {
        let mut builder = HttpResponse::builder(self.status);
        builder.content_type(self.content_type);
        for (name, value) in self.headers {
            builder.header(name, value);
        }
        builder.body(self.body)
    }
}

#[ntex::main(name = "object-storage-daemon-rs", signals = true)]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => serve().await,
        Command::Fsck { json } => {
            let env = Env::load_default().map_err(io_err)?;
            let config = ObjectStorageDaemonConfig::from_env(&env).map_err(io_err)?;
            let routing = PlaneRouting::parse(&env).map_err(io_err)?;
            let mut stores = BTreeMap::new();
            for plane in &routing.allowed_planes {
                stores.insert(
                    *plane,
                    Arc::new(
                        FsBlobStore::new_for_plane(&config.root_dir, *plane)
                            .await
                            .map_err(io_err)?,
                    ),
                );
            }
            let mut total_objects = 0_u64;
            let mut total_bytes = 0_u64;
            let mut total_unreadable = 0_u64;
            let mut planes = serde_json::Map::new();
            for (plane, store) in &stores {
                let report = fsck(store).await.map_err(io_err)?;
                total_objects += report["objects"].as_u64().unwrap_or(0);
                total_bytes += report["bytes"].as_u64().unwrap_or(0);
                total_unreadable += report["unreadable"].as_u64().unwrap_or(0);
                planes.insert(plane.as_str().to_owned(), report);
            }
            let report = json!({
                "ok": total_unreadable == 0 && planes.values().all(|value| value["ok"].as_bool().unwrap_or(false)),
                "objects": total_objects,
                "bytes": total_bytes,
                "unreadable": total_unreadable,
                "rootDir": config.root_dir,
                "planes": planes,
            });
            if json {
                println!("{}", serde_json::to_string(&report).unwrap_or_default());
            } else {
                println!(
                    "object storage fsck: {} objects, {} bytes, {} unreadable",
                    report["objects"], report["bytes"], report["unreadable"]
                );
            }
            Ok(())
        }
    }
}

fn io_err(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

async fn serve() -> std::io::Result<()> {
    let env = Env::load_default().map_err(io_err)?;
    let config = ObjectStorageDaemonConfig::from_env(&env).map_err(io_err)?;
    let listener_options = pg_http::net::listener_options_from_env().map_err(io_err)?;
    validate_listener_options(config.port, listener_options).map_err(io_err)?;
    let readiness_release = release_from_env(&env);
    // S-OPS-02: the metrics listener is a separate loopback socket, disabled unless `METRICS_BIND`
    // is set. An invalid or public bind is refused before the service listener is opened below.
    let metrics_bind =
        pg_http::metrics::parse_metrics_bind(env.get_non_empty("METRICS_BIND").as_deref());
    let metrics_registry = Arc::new(HttpMetricsRegistry::new("pg_object_storage"));
    let metrics_server = start_metrics_listener(metrics_bind.as_deref(), &metrics_registry)?;
    let routing = PlaneRouting::parse(&env).map_err(io_err)?;
    if config.require_mtls
        && routing.allowed_planes.len() > 1
        && routing.client_plane_acl.is_empty()
    {
        warn!(
            "multiple object-storage planes are enabled over mTLS without OBJECT_STORAGE_CLIENT_PLANES; \
             every plane request will be denied until client identities are mapped per plane"
        );
    }
    let mut stores = BTreeMap::new();
    for plane in &routing.allowed_planes {
        stores.insert(
            *plane,
            Arc::new(
                FsBlobStore::new_for_plane(&config.root_dir, *plane)
                    .await
                    .map_err(io_err)?,
            ),
        );
    }
    let state = DaemonState {
        stores,
        default_plane: routing.default_plane,
        client_plane_acl: routing.client_plane_acl,
        allowed_client_cns: config.allowed_client_cns.clone(),
        require_mtls: config.require_mtls,
        metrics: metrics_server
            .as_ref()
            .map(|_| Arc::clone(&metrics_registry)),
    };
    let tls = if config.require_mtls {
        let paths = pg_mtls::ServerTlsPaths {
            ca_cert: config
                .tls_ca_cert_path
                .clone()
                .map(std::path::PathBuf::from)
                .ok_or_else(|| io_err("OBJECT_STORAGE_DAEMON_TLS_CA_PATH is required"))?,
            server_cert: config
                .tls_server_cert_path
                .clone()
                .map(std::path::PathBuf::from)
                .ok_or_else(|| io_err("OBJECT_STORAGE_DAEMON_TLS_CERT_PATH is required"))?,
            server_key: config
                .tls_server_key_path
                .clone()
                .map(std::path::PathBuf::from)
                .ok_or_else(|| io_err("OBJECT_STORAGE_DAEMON_TLS_KEY_PATH is required"))?,
        };
        Some(pg_mtls::server_config(&paths).map_err(io_err)?)
    } else {
        None
    };

    let listening_default_plane = state.default_plane;
    let server = HttpServer::new(async move |_| {
        let state = state.clone();
        App::new().service(web::resource("/{tail}*").to(
            async move |req: HttpRequest, body: web::types::Payload| {
                dispatch(state.clone(), req, body).await
            },
        ))
    })
    .workers(worker_count(&env))
    .graceful_shutdown_timeout(Seconds(10));
    let listener = pg_http::net::service_listener(
        strip_ipv6_brackets(&config.bind_host),
        config.port,
        listener_options.reuse_port,
    )?;
    let local_address = listener.local_addr()?;
    let server = match &tls {
        Some(tls) => server.listen_rustls(
            listener,
            SharedCfg::new("pg-object-storage-daemon"),
            tls.config.as_ref().clone(),
        )?,
        None => server.listen(listener, SharedCfg::new("pg-object-storage-daemon"))?,
    };
    if let Some(readiness_port) = listener_options.readiness_port {
        pg_http::net::spawn_readiness_listener(readiness_port, readiness_release)?;
    }
    info!(
        bind = %local_address,
        root = %config.root_dir,
        planes = ?routing.allowed_planes.iter().map(|plane| plane.as_str()).collect::<Vec<_>>(),
        default_plane = listening_default_plane.as_str(),
        mtls = config.require_mtls,
        reuse_port = listener_options.reuse_port,
        "object-storage-daemon listening"
    );
    let _ = sd_notify::notify(&[sd_notify::NotifyState::Ready]);
    let result = server.run().await;
    // Best-effort: stop the metrics thread and release its loopback port with the process.
    if let Some(metrics) = metrics_server {
        metrics.shutdown();
    }
    result
}

/// Start the loopback `/metrics` listener; `None` when `METRICS_BIND` is unset or blank.
///
/// The bind is validated (loopback-only `ip:port`) before the socket is opened, so `0.0.0.0:9103`
/// fails the boot instead of exposing the registry.
fn start_metrics_listener(
    bind: Option<&str>,
    registry: &Arc<HttpMetricsRegistry>,
) -> std::io::Result<Option<LoopbackMetricsServer>> {
    let Some(bind) = pg_http::metrics::parse_metrics_bind(bind) else {
        return Ok(None);
    };
    let server = LoopbackMetricsServer::spawn(&bind, Arc::clone(registry)).map_err(io_err)?;
    info!(bind = %server.local_addr(), "metrics listener started");
    Ok(Some(server))
}

fn validate_listener_options(
    service_port: u16,
    options: pg_http::net::ListenerOptions,
) -> Result<(), String> {
    pg_http::net::validate_readiness_port(service_port, options)
}

fn release_from_env(env: &Env) -> String {
    env.get_non_empty("APP_RELEASE")
        .unwrap_or_else(|| "dev".to_owned())
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host)
}

const DEFAULT_HTTP_WORKERS: usize = 2;

fn worker_count(env: &Env) -> usize {
    for key in ["OBJECT_STORAGE_WORKERS", "HTTP_WORKERS"] {
        if let Some(raw) = env.get_non_empty(key) {
            if let Ok(parsed) = raw.trim().parse::<usize>() {
                if parsed > 0 {
                    return parsed;
                }
            }
        }
    }
    DEFAULT_HTTP_WORKERS
}

/// Record one finished response; a no-op when the metrics listener is disabled.
fn record_response(metrics: Option<&HttpMetricsRegistry>, status: u16, elapsed_ms: f64) {
    if let Some(metrics) = metrics {
        metrics.observe(status, elapsed_ms);
    }
}

/// Single request entry point: observe the finished response (including mTLS refusals and body
/// errors) and record its status code and elapsed milliseconds in the metrics registry.
async fn dispatch(state: DaemonState, req: HttpRequest, body: web::types::Payload) -> HttpResponse {
    let started = Instant::now();
    let response = dispatch_request(&state, req, body).await;
    record_response(
        state.metrics.as_deref(),
        response.status().as_u16(),
        started.elapsed().as_secs_f64() * 1_000.0,
    );
    response
}

async fn dispatch_request(
    state: &DaemonState,
    req: HttpRequest,
    body: web::types::Payload,
) -> HttpResponse {
    let mut verified_identity = None;
    if state.require_mtls {
        match peer_identity(&req) {
            Some(identity) if identity.allowed_by_cn_or_san(&state.allowed_client_cns) => {
                verified_identity = Some(identity);
            }
            Some(identity) => {
                warn!(
                    cn = identity.primary_cn().unwrap_or("none"),
                    "rejected mTLS client identity"
                );
                return RouteResponse::daemon_error(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    DAEMON_ERROR_FORBIDDEN,
                )
                .into_http();
            }
            None => {
                return RouteResponse::daemon_error(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    DAEMON_ERROR_FORBIDDEN,
                )
                .into_http()
            }
        }
    }
    let (explicit_plane, logical_path) = match split_plane_path(req.path()) {
        Ok(value) => value,
        Err(code) => {
            return RouteResponse::json(
                StatusCode::BAD_REQUEST,
                json!({"error": code, "path": req.path()}),
            )
            .into_http()
        }
    };
    let plane = explicit_plane.unwrap_or(state.default_plane);
    let Some(store) = state.store(plane) else {
        return RouteResponse::json(
            StatusCode::FORBIDDEN,
            json!({"error": "PLANE_NOT_ENABLED", "plane": plane.as_str()}),
        )
        .into_http();
    };
    if let Some(identity) = &verified_identity {
        if !state.identity_allowed_for_plane(identity, plane) {
            warn!(
                cn = identity.primary_cn().unwrap_or("none"),
                plane = plane.as_str(),
                "rejected cross-plane object-storage client"
            );
            return RouteResponse::daemon_error(
                StatusCode::FORBIDDEN,
                "forbidden",
                "client certificate is not authorized for this execution plane",
            )
            .into_http();
        }
    }
    let is_blob_path = logical_path.starts_with("/v1/blobs/");
    let streaming_put = req.method() == ntex::http::Method::PUT && is_blob_path;
    let skip_body =
        req.method() == ntex::http::Method::GET || req.method() == ntex::http::Method::HEAD;
    let max_body = if streaming_put {
        DEFAULT_MAX_BODY_BYTES
    } else if skip_body {
        0
    } else {
        4096
    };
    let content_length = req
        .headers()
        .get(ntex::http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok());
    if streaming_put {
        if let Err(error) = tokio::fs::create_dir_all(store.tmp_dir()).await {
            return RouteResponse::json(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"error": format!("TEMP_DIR_ERROR: {error}")}),
            )
            .into_http();
        }
    }
    let (body, body_file, body_sha256) = if streaming_put {
        let path = upload_temp_path(store);
        match read_body_to_file(body, max_body, content_length, &path).await {
            Ok((_size, sha)) => (Vec::new(), Some(path), Some(sha)),
            Err(error) => {
                let _ = tokio::fs::remove_file(&path).await;
                return RouteResponse::json(StatusCode::BAD_REQUEST, json!({"error": error}))
                    .into_http();
            }
        }
    } else if skip_body {
        // GET and HEAD do not consume a request body; skip buffering so a spoofed
        // Content-Length header on /v1/blobs/ can never reserve gigabytes of RAM.
        (Vec::new(), None, None)
    } else {
        match read_body(body, max_body, content_length).await {
            Ok(body) => (body, None, None),
            Err(error) => {
                return RouteResponse::json(StatusCode::BAD_REQUEST, json!({"error": error}))
                    .into_http()
            }
        }
    };
    let mut headers = BTreeMap::new();
    for (name, value) in req.headers() {
        if let Ok(value) = value.to_str() {
            headers.insert(name.as_str().to_ascii_lowercase(), value.to_owned());
        }
    }
    let method = req.method().as_str().to_owned();
    let path = logical_path;
    // GET streams the blob from disk in 64 KiB chunks so a multi-GB restore never lands in the
    // daemon's address space (P2 bounded-memory requirement).
    if method == "GET" {
        if let Some(rest) = path.strip_prefix("/v1/blobs/") {
            let response = stream_blob(state, plane, rest).await;
            if let Some(temp) = &body_file {
                let _ = tokio::fs::remove_file(temp).await;
            }
            return response;
        }
    }
    let response = handle_route(
        state,
        RouteRequest {
            method,
            path,
            query: req.query_string().to_owned(),
            headers,
            body,
            body_file: body_file.clone(),
            body_sha256,
            plane,
        },
    )
    .await;
    if let Some(path) = &body_file {
        let _ = tokio::fs::remove_file(path).await;
    }
    response.into_http()
}

/// Stream a stored blob from disk (P2: bounded memory on download).
async fn stream_blob(state: &DaemonState, plane: ExecutionPlane, rest: &str) -> HttpResponse {
    let Some(store) = state.store(plane) else {
        return RouteResponse::json(
            StatusCode::FORBIDDEN,
            json!({"error": "PLANE_NOT_ENABLED", "plane": plane.as_str()}),
        )
        .into_http();
    };
    let Some((bucket, rel)) = split_bucket(rest) else {
        return RouteResponse::json(
            StatusCode::BAD_REQUEST,
            json!({"error": "MISSING_BUCKET_OR_PATH"}),
        )
        .into_http();
    };
    let Ok(rel) = percent_decode(rel) else {
        return RouteResponse::json(
            StatusCode::BAD_REQUEST,
            json!({"error": "INVALID_PERCENT_ENCODING"}),
        )
        .into_http();
    };
    let path = match store.path_for(bucket, &rel) {
        Ok(path) => path,
        Err(error) => return storage_error_response(error).into_http(),
    };
    let metadata = match tokio::fs::metadata(&path).await {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => {
            return RouteResponse::json(StatusCode::NOT_FOUND, json!({"error": "BLOB_NOT_FOUND"}))
                .into_http();
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return RouteResponse::json(StatusCode::NOT_FOUND, json!({"error": "BLOB_NOT_FOUND"}))
                .into_http();
        }
        Err(error) => {
            return RouteResponse::json(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"error": format!("STAT_FAILED: {error}")}),
            )
            .into_http();
        }
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(error) => {
            return RouteResponse::json(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"error": format!("READ_FAILED: {error}")}),
            )
            .into_http();
        }
    };
    let stream = tokio_util::io::ReaderStream::with_capacity(file, 64 * 1024);
    // `tokio_util` and `ntex` ship different `Bytes` types; converting each 64 KiB chunk keeps the
    // body streamed rather than buffered.
    use futures_util::TryStreamExt as _;
    let stream = stream.map_ok(|chunk| ntex::util::Bytes::from(chunk.to_vec()));
    let mut builder = HttpResponse::Ok();
    builder.content_type("application/octet-stream");
    builder.header("content-length", metadata.len().to_string());
    builder.streaming(stream)
}

async fn handle_route(state: &DaemonState, request: RouteRequest) -> RouteResponse {
    // `dispatch_request` normalizes and ACL-checks the single `/v1/planes/{PLANE}` prefix before
    // calling here. Never rewrite `request.plane` a second time; reject any lingering prefix.
    if request.path.starts_with("/v1/planes/") {
        return RouteResponse::json(
            StatusCode::BAD_REQUEST,
            json!({"error": "INVALID_PLANE_PATH", "path": request.path}),
        );
    }
    let Some(store) = state.store(request.plane) else {
        return RouteResponse::json(
            StatusCode::FORBIDDEN,
            json!({"error": "PLANE_NOT_ENABLED", "plane": request.plane.as_str()}),
        );
    };
    if request.method == "GET" && request.path == "/v1/health" {
        let health = store.health_check().await;
        let status = if health.ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        };
        return RouteResponse::json(status, serde_json::to_value(health).unwrap_or_default());
    }

    if let Some(rest) = request.path.strip_prefix("/v1/blobs/") {
        let Some((bucket, rel)) = split_bucket(rest) else {
            return RouteResponse::json(
                StatusCode::BAD_REQUEST,
                json!({"error": "MISSING_BUCKET_OR_PATH"}),
            );
        };
        let Ok(rel) = percent_decode(rel) else {
            return RouteResponse::json(
                StatusCode::BAD_REQUEST,
                json!({"error": "INVALID_PERCENT_ENCODING"}),
            );
        };
        return match request.method.as_str() {
            "PUT" => {
                let actual = match request.body_sha256.as_deref() {
                    Some(sha) => sha.to_owned(),
                    None => hex::encode(pg_crypto::sha256(&request.body)),
                };
                if let Some(expected) = request.header("x-content-sha256") {
                    if expected.len() != 64
                        || !expected.bytes().all(|byte| byte.is_ascii_hexdigit())
                    {
                        return RouteResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({
                                "error": "INVALID_SHA256_HEADER",
                                "message": "x-content-sha256 must be 64 hexadecimal characters"
                            }),
                        );
                    }
                    if !actual.eq_ignore_ascii_case(expected) {
                        return RouteResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({
                                "error": "SHA256_MISMATCH_ON_PUT",
                                "expectedSha": expected,
                                "actualSha": actual
                            }),
                        );
                    }
                }
                let result = if let Some(path) = &request.body_file {
                    // `actual` was computed while the body was spooled; publish by rename.
                    store
                        .publish_spooled_file(bucket, &rel, path, &actual)
                        .await
                } else {
                    store
                        .put_with_sha256(bucket, &rel, &request.body, Some(&actual))
                        .await
                };
                match result {
                    Ok((byte_size, sha256_hex)) => RouteResponse::json(
                        StatusCode::CREATED,
                        json!({"byteSize": byte_size, "sha256Hex": sha256_hex}),
                    ),
                    Err(error) => storage_error_response(error),
                }
            }
            "HEAD" => match store.stat(bucket, &rel).await {
                Ok((false, _)) => RouteResponse {
                    status: StatusCode::NOT_FOUND,
                    content_type: "application/octet-stream",
                    headers: Vec::new(),
                    body: Vec::new(),
                },
                Ok((true, size)) => RouteResponse {
                    status: StatusCode::OK,
                    content_type: "application/octet-stream",
                    headers: vec![
                        ("content-length".to_owned(), size.to_string()),
                        ("x-blob-byte-size".to_owned(), size.to_string()),
                    ],
                    body: Vec::new(),
                },
                Err(error) => storage_error_response(error),
            },
            "GET" => match store.read_bytes(bucket, &rel).await {
                Ok(bytes) => RouteResponse {
                    status: StatusCode::OK,
                    content_type: "application/octet-stream",
                    headers: vec![("content-length".to_owned(), bytes.len().to_string())],
                    body: bytes,
                },
                Err(StorageError::NotFound) => {
                    RouteResponse::json(StatusCode::NOT_FOUND, json!({"error": "BLOB_NOT_FOUND"}))
                }
                Err(error) => storage_error_response(error),
            },
            _ => RouteResponse::json(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"error": "METHOD_NOT_ALLOWED", "path": request.path}),
            ),
        };
    }

    if request.method == "POST" {
        if let Some(rest) = request.path.strip_prefix("/v1/trash/") {
            let Some((bucket, rel)) = split_bucket(rest) else {
                return RouteResponse::json(
                    StatusCode::BAD_REQUEST,
                    json!({"error": "MISSING_BUCKET_OR_PATH"}),
                );
            };
            let Ok(rel) = percent_decode(rel) else {
                return RouteResponse::json(
                    StatusCode::BAD_REQUEST,
                    json!({"error": "INVALID_PERCENT_ENCODING"}),
                );
            };
            let trash_date = if request.body.is_empty() {
                None
            } else {
                match serde_json::from_slice::<serde_json::Value>(&request.body) {
                    Ok(value) => value
                        .get("trashDateIso")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned),
                    Err(error) => {
                        return RouteResponse::json(
                            StatusCode::BAD_REQUEST,
                            json!({"error": format!("INVALID_JSON: {error}")}),
                        )
                    }
                }
            };
            return match store
                .move_to_trash(bucket, &rel, trash_date.as_deref())
                .await
            {
                Ok(()) => RouteResponse::json(StatusCode::OK, json!({"ok": true})),
                Err(error) => storage_error_response(error),
            };
        }
        if request.path == "/v1/purge-trash" {
            let cutoff = serde_json::from_slice::<serde_json::Value>(&request.body)
                .ok()
                .and_then(|value| {
                    value
                        .get("cutoffDateIso")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            if !valid_day(&cutoff) {
                return RouteResponse::json(
                    StatusCode::BAD_REQUEST,
                    json!({"error": "INVALID_CUTOFF_DATE"}),
                );
            }
            return match store.purge_trash_older_than(&cutoff).await {
                Ok(purged) => {
                    RouteResponse::json(StatusCode::OK, json!({"ok": true, "purgedCount": purged}))
                }
                Err(error) => storage_error_response(error),
            };
        }
    }

    if request.method == "GET" {
        if let Some(raw_bucket) = request.path.strip_prefix("/v1/list/") {
            let Ok(bucket_raw) = percent_decode(raw_bucket) else {
                return RouteResponse::json(
                    StatusCode::BAD_REQUEST,
                    json!({"error": "INVALID_PERCENT_ENCODING"}),
                );
            };
            let Some(bucket) = BucketTier::parse(&bucket_raw) else {
                return RouteResponse::json(
                    StatusCode::BAD_REQUEST,
                    json!({"error": format!("Invalid storage bucket tier: {bucket_raw}")}),
                );
            };
            let prefix = query_value(&request.query, "prefix").unwrap_or_default();
            return match store.list(bucket, &prefix).await {
                Ok(items) => RouteResponse::json(StatusCode::OK, json!({"items": items})),
                Err(error) => storage_error_response(error),
            };
        }
    }

    RouteResponse::json(
        StatusCode::NOT_FOUND,
        json!({"error": "ROUTE_NOT_FOUND", "path": request.path}),
    )
}

fn peer_identity(req: &HttpRequest) -> Option<pg_mtls::PeerIdentity> {
    let io = req.io()?;
    let certificate = io.query::<PeerCertDer>().into_inner()?;
    pg_mtls::identity_from_ntex(&certificate.0).ok()
}

/// Split an optional plane prefix from a route path: `/v1/planes/SANDBOX/blobs/...` becomes
/// `(Some(Sandbox), "/v1/blobs/...")`. Legacy `/v1/...` paths return `(None, path)`.
fn split_plane_path(path: &str) -> Result<(Option<ExecutionPlane>, String), &'static str> {
    if let Some(rest) = path.strip_prefix("/v1/planes/") {
        let Some((raw, suffix)) = rest.split_once('/') else {
            return Err("INVALID_PLANE_PATH");
        };
        let Some(plane) = ExecutionPlane::parse(raw) else {
            return Err("INVALID_PLANE");
        };
        if suffix == "planes" || suffix.starts_with("planes/") {
            return Err("INVALID_PLANE_PATH");
        }
        return Ok((Some(plane), format!("/v1/{suffix}")));
    }
    Ok((None, path.to_owned()))
}

fn split_bucket(rest: &str) -> Option<(BucketTier, &str)> {
    let (bucket_raw, rel) = rest.split_once('/')?;
    let bucket_raw = percent_decode(bucket_raw).ok()?;
    let bucket = BucketTier::parse(&bucket_raw)?;
    if rel.is_empty() {
        return None;
    }
    Some((bucket, rel))
}

fn query_value(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            return percent_decode(value).ok();
        }
    }
    None
}

fn percent_decode(value: &str) -> Result<String, ()> {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(());
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).map_err(|_| ())?;
            let decoded = u8::from_str_radix(hex, 16).map_err(|_| ())?;
            output.push(decoded);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).map_err(|_| ())
}

fn valid_day(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

/// Spool path for a streaming PUT. It lives inside the vault's disk-backed `tmp/` directory,
/// never the (possibly tmpfs) system temp dir, and uses a random suffix so two concurrent PUTs
/// cannot collide.
fn upload_temp_path(store: &FsBlobStore) -> std::path::PathBuf {
    store
        .tmp_dir()
        .join(format!("upload-{}.part", uuid::Uuid::new_v4()))
}

async fn read_body_to_file(
    mut body: web::types::Payload,
    max: usize,
    content_length: Option<usize>,
    path: &std::path::Path,
) -> Result<(u64, String), String> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncWriteExt;
    if let Some(len) = content_length {
        if len > max {
            return Err(format!("Request body exceeds {max} bytes"));
        }
    }
    let spooled = async {
        let mut file = tokio::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o640)
            .open(path)
            .await
            .map_err(|error| format!("TEMP_FILE_ERROR: {error}"))?;
        let mut hasher = Sha256::new();
        let mut total = 0_u64;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|error| format!("PAYLOAD_ERROR: {error}"))?;
            if total.saturating_add(chunk.len() as u64) > max as u64 {
                return Err(format!("Request body exceeds {max} bytes"));
            }
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|error| format!("TEMP_FILE_ERROR: {error}"))?;
            total += chunk.len() as u64;
        }
        file.sync_all()
            .await
            .map_err(|error| format!("TEMP_FILE_ERROR: {error}"))?;
        Ok((total, hex::encode(hasher.finalize())))
    }
    .await;
    if spooled.is_err() {
        let _ = tokio::fs::remove_file(path).await;
    }
    spooled
}

async fn read_body(
    mut body: web::types::Payload,
    max: usize,
    content_length: Option<usize>,
) -> Result<Vec<u8>, String> {
    use futures_util::StreamExt;
    if let Some(len) = content_length {
        if len > max {
            return Err(format!("Request body exceeds {max} bytes"));
        }
    }
    let mut output = Vec::with_capacity(
        content_length
            .unwrap_or(0)
            .min(max)
            .min(MAX_INITIAL_BODY_CAPACITY),
    );
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|error| format!("PAYLOAD_ERROR: {error}"))?;
        if output.len().saturating_add(chunk.len()) > max {
            return Err(format!("Request body exceeds {max} bytes"));
        }
        output.extend_from_slice(&chunk);
    }
    Ok(output)
}

fn storage_error_response(error: StorageError) -> RouteResponse {
    let client = matches!(
        error,
        StorageError::UnsafePath(_)
            | StorageError::Traversal(_)
            | StorageError::InvalidBucket(_)
            | StorageError::BodyTooLarge(_)
    );
    if client {
        RouteResponse::json(StatusCode::BAD_REQUEST, json!({"error": error.to_string()}))
    } else if matches!(error, StorageError::NotFound) {
        RouteResponse::json(StatusCode::NOT_FOUND, json!({"error": "BLOB_NOT_FOUND"}))
    } else {
        error!(error = %error, "object storage failure");
        RouteResponse::json(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": error.to_string()}),
        )
    }
}

async fn fsck(store: &FsBlobStore) -> Result<serde_json::Value, StorageError> {
    let mut objects = 0_u64;
    let mut bytes = 0_u64;
    let mut unreadable = 0_u64;
    for bucket in [BucketTier::Hot, BucketTier::Cold, BucketTier::Quarantine] {
        for BlobListEntry {
            rel_path,
            byte_size,
            ..
        } in store.list(bucket, "").await?
        {
            objects += 1;
            bytes += byte_size;
            if store.read_bytes(bucket, &rel_path).await.is_err() {
                unreadable += 1;
            }
        }
    }
    let health = store.health_check().await;
    Ok(json!({
        "ok": unreadable == 0 && health.ok,
        "objects": objects,
        "bytes": bytes,
        "unreadable": unreadable,
        "rootDir": store.root_dir().display().to_string(),
        "freeBytes": health.free_bytes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn state() -> (tempfile::TempDir, DaemonState) {
        let (dir, state) = state_for_planes(&[ExecutionPlane::Live]).await;
        (dir, state)
    }

    async fn state_for_planes(planes: &[ExecutionPlane]) -> (tempfile::TempDir, DaemonState) {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut stores = BTreeMap::new();
        for plane in planes {
            stores.insert(
                *plane,
                Arc::new(
                    FsBlobStore::new_for_plane(dir.path(), *plane)
                        .await
                        .expect("store"),
                ),
            );
        }
        (
            dir,
            DaemonState {
                stores,
                default_plane: planes.first().copied().unwrap_or(ExecutionPlane::Live),
                client_plane_acl: BTreeMap::new(),
                allowed_client_cns: vec!["object-storage-client".to_owned()],
                require_mtls: false,
                metrics: None,
            },
        )
    }

    async fn state_with_metrics() -> (tempfile::TempDir, DaemonState, Arc<HttpMetricsRegistry>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsBlobStore::new_for_plane(dir.path(), ExecutionPlane::Live)
            .await
            .expect("store");
        let registry = Arc::new(HttpMetricsRegistry::new("pg_object_storage"));
        (
            dir,
            DaemonState {
                stores: BTreeMap::from([(ExecutionPlane::Live, Arc::new(store))]),
                default_plane: ExecutionPlane::Live,
                client_plane_acl: BTreeMap::new(),
                allowed_client_cns: vec!["object-storage-client".to_owned()],
                require_mtls: false,
                metrics: Some(Arc::clone(&registry)),
            },
            registry,
        )
    }

    fn scrape(addr: std::net::SocketAddr) -> String {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(addr).expect("connect to loopback metrics");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .expect("read timeout");
        stream
            .write_all(b"GET /metrics HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
            .expect("write scrape");
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read scrape");
        response
    }

    fn request_for(path: &str) -> HttpRequest {
        ntex::web::test::TestRequest::default()
            .uri(path)
            .to_http_request()
    }

    fn request(method: &str, path: &str, body: &[u8]) -> RouteRequest {
        RouteRequest {
            method: method.to_owned(),
            path: path.to_owned(),
            query: String::new(),
            headers: BTreeMap::new(),
            body: body.to_vec(),
            body_file: None,
            body_sha256: None,
            plane: ExecutionPlane::Live,
        }
    }

    #[tokio::test]
    async fn put_get_head_and_missing() {
        let (_dir, state) = state().await;
        let put = handle_route(
            &state,
            request("PUT", "/v1/blobs/HOT/2026/11/a.bin", b"hello"),
        )
        .await;
        assert_eq!(put.status, StatusCode::CREATED);
        let body: serde_json::Value = serde_json::from_slice(&put.body).expect("json");
        assert_eq!(body["byteSize"], 5);

        let get = handle_route(&state, request("GET", "/v1/blobs/HOT/2026/11/a.bin", b"")).await;
        assert_eq!(get.status, StatusCode::OK);
        assert_eq!(get.body, b"hello");

        let head = handle_route(&state, request("HEAD", "/v1/blobs/HOT/2026/11/a.bin", b"")).await;
        assert_eq!(head.status, StatusCode::OK);
        assert!(head
            .headers
            .iter()
            .any(|(name, value)| name == "x-blob-byte-size" && value == "5"));

        let missing = handle_route(
            &state,
            request("GET", "/v1/blobs/HOT/2026/11/nope.bin", b""),
        )
        .await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn sha256_guard_rejects_mismatch() {
        let (_dir, state) = state().await;
        let mut request = request("PUT", "/v1/blobs/HOT/a.bin", b"hello");
        request
            .headers
            .insert("x-content-sha256".to_owned(), "0".repeat(64));
        let response = handle_route(&state, request).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST);
        assert!(String::from_utf8_lossy(&response.body).contains("SHA256_MISMATCH_ON_PUT"));
    }

    #[tokio::test]
    async fn trash_list_and_purge() {
        let (_dir, state) = state().await;
        handle_route(&state, request("PUT", "/v1/blobs/COLD/2026/11/a.bin", b"x")).await;
        let list = handle_route(&state, request("GET", "/v1/list/COLD", b"")).await;
        assert_eq!(list.status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&list.body).contains("2026/11/a.bin"));

        let mut trash = request("POST", "/v1/trash/COLD/2026/11/a.bin", b"");
        trash.body = br#"{"trashDateIso":"2026-11-01"}"#.to_vec();
        assert_eq!(handle_route(&state, trash).await.status, StatusCode::OK);

        let purge = request(
            "POST",
            "/v1/purge-trash",
            br#"{"cutoffDateIso":"2026-11-02"}"#,
        );
        let response = handle_route(&state, purge).await;
        assert_eq!(response.status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&response.body).contains("\"purgedCount\":1"));
    }

    #[tokio::test]
    async fn unknown_routes_and_traversal() {
        let (_dir, state) = state().await;
        let unknown = handle_route(&state, request("GET", "/v1/nope", b"")).await;
        assert_eq!(unknown.status, StatusCode::NOT_FOUND);
        let traversal = handle_route(&state, request("PUT", "/v1/blobs/HOT/../escape", b"x")).await;
        assert_eq!(traversal.status, StatusCode::BAD_REQUEST);
        // The same attempt percent-encoded must not reach the filesystem either.
        for path in [
            "/v1/blobs/HOT/%2e%2e%2fescape",
            "/v1/blobs/HOT/..%2fescape",
            "/v1/blobs/HOT/%2e%2e/escape",
        ] {
            let encoded = handle_route(&state, request("PUT", path, b"x")).await;
            assert_eq!(encoded.status, StatusCode::BAD_REQUEST, "{path}");
        }
    }

    #[test]
    fn percent_decodes_paths() {
        assert_eq!(percent_decode("a%20b").expect("decode"), "a b");
        assert_eq!(percent_decode("a/b").expect("decode"), "a/b");
        assert!(percent_decode("%zz").is_err());
    }

    #[test]
    fn splits_bucket_and_path() {
        let (bucket, rel) = split_bucket("HOT/2026/11/a.bin").expect("split");
        assert_eq!(bucket, BucketTier::Hot);
        assert_eq!(rel, "2026/11/a.bin");
        assert!(split_bucket("HOT").is_none());
        assert!(split_bucket("NOPE/a").is_none());
    }

    #[test]
    fn listener_options_validation_honors_reuse_port_and_readiness_port() {
        let plain = pg_http::net::parse_listener_options(None, None).expect("default");
        assert!(!plain.reuse_port);
        assert_eq!(plain.readiness_port, None);
        assert!(validate_listener_options(4095, plain).is_ok());

        let handoff =
            pg_http::net::parse_listener_options(Some("1"), Some("44095")).expect("handoff");
        assert!(handoff.reuse_port);
        assert_eq!(handoff.readiness_port, Some(44_095));
        assert!(validate_listener_options(4095, handoff).is_ok());

        let colliding = pg_http::net::ListenerOptions {
            reuse_port: true,
            readiness_port: Some(4095),
        };
        assert!(validate_listener_options(4095, colliding).is_err());

        let zero = pg_http::net::ListenerOptions {
            reuse_port: false,
            readiness_port: Some(0),
        };
        assert!(validate_listener_options(4095, zero).is_err());
        assert!(pg_http::net::parse_listener_options(Some("bogus"), None).is_err());
    }

    #[test]
    fn release_from_env_and_ipv6_brackets() {
        assert_eq!(release_from_env(&Env::default()), "dev");
        assert_eq!(
            release_from_env(&Env::default().with_value("APP_RELEASE", "2026.11.30-abc")),
            "2026.11.30-abc"
        );
        assert_eq!(strip_ipv6_brackets("[::1]"), "::1");
        assert_eq!(strip_ipv6_brackets("0.0.0.0"), "0.0.0.0");
    }

    #[test]
    fn metrics_are_disabled_when_the_bind_is_unset_or_blank() {
        for unset in [None, Some(""), Some("   ")] {
            assert!(pg_http::metrics::parse_metrics_bind(unset).is_none());
        }
        let registry = Arc::new(HttpMetricsRegistry::new("pg_object_storage"));
        assert!(start_metrics_listener(None, &registry)
            .expect("disabled")
            .is_none());
    }

    #[test]
    fn metrics_refuse_a_public_or_invalid_bind_before_listening() {
        let registry = Arc::new(HttpMetricsRegistry::new("pg_object_storage"));
        let started = start_metrics_listener(Some("0.0.0.0:9103"), &registry);
        let error = started.expect_err("public bind must be refused");
        assert!(error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));

        for invalid in ["localhost:9103", "127.0.0.1", "nope"] {
            let started = start_metrics_listener(Some(invalid), &registry);
            let error = started.expect_err("invalid bind must be refused");
            assert!(error.to_string().contains("METRICS_BIND_INVALID"));
        }
    }

    #[test]
    fn the_metrics_listener_serves_prometheus_text_and_stops_cleanly() {
        use pg_http::metrics::GaugeSample;

        let registry = Arc::new(HttpMetricsRegistry::new("pg_object_storage"));
        record_response(Some(&registry), 200, 1.5);
        registry.register_gauge_collector(|| {
            let sample = GaugeSample::uint("pg_object_storage_test_bytes", "Test gauge.", 3);
            vec![sample.with_label("bucket", "HOT")]
        });
        let started = start_metrics_listener(Some("127.0.0.1:0"), &registry);
        let server = started.expect("spawn metrics").expect("metrics enabled");
        assert!(server.local_addr().ip().is_loopback());

        let response = scrape(server.local_addr());
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(response.contains("text/plain; version=0.0.4; charset=utf-8"));
        assert!(response.contains("# TYPE pg_object_storage_http_requests_total counter\n"));
        assert!(response.contains("# TYPE pg_object_storage_http_request_duration_ms"));
        assert!(response.contains("pg_object_storage_http_requests_total 1\n"));
        assert!(response.contains("pg_object_storage_http_responses_total{class=\"2xx\"} 1\n"));
        assert!(response.contains("# TYPE pg_object_storage_uptime_seconds gauge\n"));
        assert!(response.contains("pg_object_storage_test_bytes{bucket=\"HOT\"} 3\n"));
        server.shutdown();
    }

    #[test]
    fn response_observation_counts_2xx_4xx_5xx_and_is_a_no_op_when_disabled() {
        let registry = HttpMetricsRegistry::new("pg_object_storage");
        record_response(Some(&registry), 200, 1.0);
        record_response(Some(&registry), 404, 2.0);
        record_response(Some(&registry), 503, 3.0);
        record_response(None, 500, 4.0);

        let text = registry.render();
        assert!(text.contains("pg_object_storage_http_requests_total 3\n"));
        assert!(text.contains("pg_object_storage_http_responses_total{class=\"2xx\"} 1\n"));
        assert!(text.contains("pg_object_storage_http_responses_total{class=\"4xx\"} 1\n"));
        assert!(text.contains("pg_object_storage_http_responses_total{class=\"5xx\"} 1\n"));
    }

    #[tokio::test]
    async fn dispatch_observes_routed_and_mtls_refused_responses() {
        let (_dir, state, registry) = state_with_metrics().await;
        let payload = || web::types::Payload(ntex::http::Payload::None);

        let ok = dispatch(state.clone(), request_for("/v1/health"), payload()).await;
        assert_eq!(ok.status(), StatusCode::OK);
        let missing = dispatch(state.clone(), request_for("/v1/nope"), payload()).await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let mut refused_state = state;
        refused_state.require_mtls = true;
        let refused = dispatch(refused_state, request_for("/v1/health"), payload()).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);

        let text = registry.render();
        assert!(text.contains("pg_object_storage_http_requests_total 3\n"));
        assert!(text.contains("pg_object_storage_http_responses_total{class=\"2xx\"} 1\n"));
        assert!(text.contains("pg_object_storage_http_responses_total{class=\"4xx\"} 2\n"));
    }

    #[test]
    fn worker_count_defaults_to_two_and_honors_env_overrides() {
        let empty = Env::default();
        assert_eq!(worker_count(&empty), 2);

        let generic = Env::default().with_value("HTTP_WORKERS", "4");
        assert_eq!(worker_count(&generic), 4);

        let specific = Env::default()
            .with_value("OBJECT_STORAGE_WORKERS", "6")
            .with_value("HTTP_WORKERS", "4");
        assert_eq!(worker_count(&specific), 6);

        let invalid = Env::default()
            .with_value("OBJECT_STORAGE_WORKERS", "0")
            .with_value("HTTP_WORKERS", "bad");
        assert_eq!(worker_count(&invalid), 2);
    }

    async fn handle_plane_route(state: &DaemonState, mut req: RouteRequest) -> RouteResponse {
        match split_plane_path(&req.path) {
            Ok((plane, logical)) => {
                if let Some(plane) = plane {
                    req.plane = plane;
                }
                req.path = logical;
                handle_route(state, req).await
            }
            Err(code) => RouteResponse::json(StatusCode::BAD_REQUEST, json!({"error": code})),
        }
    }

    #[tokio::test]
    async fn plane_prefixed_paths_are_physically_isolated_and_cross_plane_paths_denied() {
        let (dir, plane_state) =
            state_for_planes(&[ExecutionPlane::Live, ExecutionPlane::Sandbox]).await;
        let put = handle_plane_route(
            &plane_state,
            request("PUT", "/v1/planes/SANDBOX/blobs/HOT/a.bin", b"sandbox"),
        )
        .await;
        assert_eq!(put.status, StatusCode::CREATED);
        let get_live = handle_plane_route(
            &plane_state,
            request("GET", "/v1/planes/LIVE/blobs/HOT/a.bin", b""),
        )
        .await;
        assert_eq!(get_live.status, StatusCode::NOT_FOUND);
        let get_sandbox = handle_plane_route(
            &plane_state,
            request("GET", "/v1/planes/SANDBOX/blobs/HOT/a.bin", b""),
        )
        .await;
        assert_eq!(get_sandbox.status, StatusCode::OK);
        assert_eq!(get_sandbox.body, b"sandbox");
        assert!(dir.path().join("sandbox/hot/a.bin").is_file());
        assert!(!dir.path().join("live/hot/a.bin").exists());

        // A single-plane daemon refuses the disabled plane path even when it is named explicitly.
        let (_single_dir, single) = state().await;
        let denied = handle_plane_route(
            &single,
            request("PUT", "/v1/planes/SANDBOX/blobs/HOT/x.bin", b"x"),
        )
        .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        let invalid =
            handle_plane_route(&single, request("GET", "/v1/planes/NOPE/blobs/HOT/x", b"")).await;
        assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn double_plane_prefix_is_rejected_without_plane_rewrite() {
        assert_eq!(
            split_plane_path("/v1/planes/SANDBOX/planes/LIVE/purge-trash"),
            Err("INVALID_PLANE_PATH")
        );
        assert_eq!(
            split_plane_path("/v1/planes/SANDBOX/planes/LIVE/blobs/HOT/key"),
            Err("INVALID_PLANE_PATH")
        );
        assert_eq!(
            split_plane_path("/v1/planes/SANDBOX/planes"),
            Err("INVALID_PLANE_PATH")
        );

        let (_dir, plane_state) =
            state_for_planes(&[ExecutionPlane::Live, ExecutionPlane::Sandbox]).await;
        let direct = handle_route(
            &plane_state,
            request("POST", "/v1/planes/LIVE/purge-trash", b"{}"),
        )
        .await;
        assert_eq!(direct.status, StatusCode::BAD_REQUEST);
        assert!(String::from_utf8_lossy(&direct.body).contains("INVALID_PLANE_PATH"));

        let payload = web::types::Payload(ntex::http::Payload::None);
        let dispatched = dispatch(
            plane_state,
            ntex::web::test::TestRequest::default()
                .method(ntex::http::Method::POST)
                .uri("/v1/planes/SANDBOX/planes/LIVE/purge-trash")
                .to_http_request(),
            payload,
        )
        .await;
        assert_eq!(dispatched.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn get_and_head_on_blobs_ignore_huge_content_length_without_oom() {
        let (_dir, state) = state().await;
        for method in [ntex::http::Method::GET, ntex::http::Method::HEAD] {
            let req = ntex::web::test::TestRequest::default()
                .method(method)
                .uri("/v1/blobs/HOT/missing.bin")
                .header("content-length", "8589934592")
                .to_http_request();
            let payload = web::types::Payload(ntex::http::Payload::None);
            let response = dispatch(state.clone(), req, payload).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }

    #[tokio::test]
    async fn sha256_header_validation_rejects_malformed_and_accepts_uppercase() {
        let (_dir, state) = state().await;
        let invalid_hex = "z".repeat(64);
        let padded = format!(" {} ", "0".repeat(62));
        for bad in ["", "abcd", invalid_hex.as_str(), padded.as_str()] {
            let mut req = request("PUT", "/v1/blobs/HOT/a.bin", b"hello");
            req.headers
                .insert("x-content-sha256".to_owned(), bad.to_owned());
            let response = handle_route(&state, req).await;
            assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad:?}");
            assert!(
                String::from_utf8_lossy(&response.body).contains("INVALID_SHA256_HEADER"),
                "{bad:?}"
            );
        }
        let upper_sha = hex::encode(pg_crypto::sha256(b"hello")).to_ascii_uppercase();
        let mut req = request("PUT", "/v1/blobs/HOT/upper.bin", b"hello");
        req.headers.insert("x-content-sha256".to_owned(), upper_sha);
        let response = handle_route(&state, req).await;
        assert_eq!(response.status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn purge_trash_is_scoped_to_the_requested_plane() {
        let (_dir, state) =
            state_for_planes(&[ExecutionPlane::Live, ExecutionPlane::Sandbox]).await;
        for plane in ["LIVE", "SANDBOX"] {
            let put = handle_plane_route(
                &state,
                request(
                    "PUT",
                    &format!("/v1/planes/{plane}/blobs/COLD/a.bin"),
                    plane.as_bytes(),
                ),
            )
            .await;
            assert_eq!(put.status, StatusCode::CREATED);
            let mut trash = request("POST", &format!("/v1/planes/{plane}/trash/COLD/a.bin"), b"");
            trash.body = br#"{"trashDateIso":"2026-12-01"}"#.to_vec();
            assert_eq!(
                handle_plane_route(&state, trash).await.status,
                StatusCode::OK
            );
        }
        let purge = request(
            "POST",
            "/v1/planes/LIVE/purge-trash",
            br#"{"cutoffDateIso":"2026-12-02"}"#,
        );
        let response = handle_plane_route(&state, purge).await;
        assert_eq!(response.status, StatusCode::OK);
        assert!(
            String::from_utf8_lossy(&response.body).contains("\"purgedCount\":1"),
            "LIVE purge must not count or delete SANDBOX trash"
        );
        let list =
            handle_plane_route(&state, request("GET", "/v1/planes/SANDBOX/list/COLD", b"")).await;
        assert_eq!(list.status, StatusCode::OK);
    }

    #[test]
    fn plane_routing_parses_lists_and_client_acl_and_rejects_invalid_values() {
        let env = Env::default()
            .with_value("OBJECT_STORAGE_PLANES", "LIVE,SANDBOX")
            .with_value("OBJECT_STORAGE_PLANE", "LIVE")
            .with_value(
                "OBJECT_STORAGE_CLIENT_PLANES",
                "object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX;object-storage-client=LIVE,SANDBOX;backup-daemon=LIVE,SANDBOX",
            );
        let routing = PlaneRouting::parse(&env).expect("routing");
        assert_eq!(
            routing.allowed_planes,
            vec![ExecutionPlane::Live, ExecutionPlane::Sandbox]
        );
        assert_eq!(routing.default_plane, ExecutionPlane::Live);
        assert_eq!(
            routing.client_plane_acl.get("object-storage-live-client"),
            Some(&vec![ExecutionPlane::Live])
        );
        assert_eq!(
            routing
                .client_plane_acl
                .get("object-storage-sandbox-client"),
            Some(&vec![ExecutionPlane::Sandbox])
        );
        assert_eq!(
            routing.client_plane_acl.get("object-storage-client"),
            Some(&vec![ExecutionPlane::Live, ExecutionPlane::Sandbox])
        );
        assert_eq!(
            routing.client_plane_acl.get("backup-daemon"),
            Some(&vec![ExecutionPlane::Live, ExecutionPlane::Sandbox])
        );
        assert!(PlaneRouting::parse(
            &Env::default().with_value("OBJECT_STORAGE_PLANES", "LIVE,NOPE")
        )
        .is_err());
        assert!(PlaneRouting::parse(
            &Env::default()
                .with_value("OBJECT_STORAGE_PLANES", "LIVE")
                .with_value("OBJECT_STORAGE_PLANE", "SANDBOX")
        )
        .is_err());
        assert!(PlaneRouting::parse(
            &Env::default()
                .with_value("OBJECT_STORAGE_PLANES", "LIVE")
                .with_value("OBJECT_STORAGE_CLIENT_PLANES", "bad")
        )
        .is_err());

        // Default single-plane routing keeps the legacy LIVE default.
        let default = PlaneRouting::parse(&Env::default()).expect("default routing");
        assert_eq!(default.allowed_planes, vec![ExecutionPlane::Live]);
        assert_eq!(default.default_plane, ExecutionPlane::Live);
    }

    #[tokio::test]
    async fn client_plane_acl_fails_closed_for_multi_plane_daemons() {
        let (_dir, mut multi_state) =
            state_for_planes(&[ExecutionPlane::Live, ExecutionPlane::Sandbox]).await;
        multi_state.require_mtls = true;
        multi_state.client_plane_acl = BTreeMap::from([
            (
                "object-storage-sandbox".to_owned(),
                vec![ExecutionPlane::Sandbox],
            ),
            ("object-storage-live".to_owned(), vec![ExecutionPlane::Live]),
        ]);
        let sandbox_identity = pg_mtls::PeerIdentity {
            common_names: vec!["object-storage-sandbox".to_owned()],
            dns_names: Vec::new(),
            ip_addresses: Vec::new(),
            authorized_by_ca: true,
        };
        let live_identity = pg_mtls::PeerIdentity {
            common_names: vec!["object-storage-live".to_owned()],
            dns_names: Vec::new(),
            ip_addresses: Vec::new(),
            authorized_by_ca: true,
        };
        assert!(multi_state.identity_allowed_for_plane(&sandbox_identity, ExecutionPlane::Sandbox));
        assert!(!multi_state.identity_allowed_for_plane(&sandbox_identity, ExecutionPlane::Live));
        assert!(multi_state.identity_allowed_for_plane(&live_identity, ExecutionPlane::Live));
        assert!(!multi_state.identity_allowed_for_plane(&live_identity, ExecutionPlane::Sandbox));

        // An unmapped identity is denied when more than one plane is exposed.
        let unknown = pg_mtls::PeerIdentity {
            common_names: vec!["other-client".to_owned()],
            dns_names: Vec::new(),
            ip_addresses: Vec::new(),
            authorized_by_ca: true,
        };
        assert!(!multi_state.identity_allowed_for_plane(&unknown, ExecutionPlane::Live));
        assert!(!multi_state.identity_allowed_for_plane(&unknown, ExecutionPlane::Sandbox));

        // Single-plane daemons keep the legacy allowed-CN behaviour.
        let (_dir, mut single) = state().await;
        single.require_mtls = true;
        assert!(single.identity_allowed_for_plane(&unknown, ExecutionPlane::Live));
        assert!(!single.identity_allowed_for_plane(&unknown, ExecutionPlane::Sandbox));
    }
}
