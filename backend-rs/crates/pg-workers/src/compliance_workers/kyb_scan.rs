//! KYB document malware scanning (AUTO-06, decision D5).
//!
//! Ports `engine/workers/KybScanWorker.ts` and `lib/kybScanner.ts`.
//!
//! The worker is NOT a singleton: every node claims its own batch with `FOR UPDATE SKIP LOCKED`
//! inside a short transaction and leases the document for five minutes through `av_next_scan_at`,
//! so a crashed node's claim becomes eligible again and a live claim is never stolen.
//!
//! - `PENDING` documents are scanned, and `CLEAN` documents are re-scanned once
//!   `KYB_RESCAN_DAYS` have passed (zero turns re-scanning off).
//! - A scanner failure is FAIL CLOSED: the document stays `PENDING` (or keeps its previous `CLEAN`
//!   verdict on a re-scan), the error is stored in `av_last_error`, and the retry backs off
//!   `1 min * 2^(attempt-1)` up to six hours. After `KYB_SCAN_MAX_ATTEMPTS` failures ONE keyed P2
//!   case `kyb-scan-failed:<id>` is opened; the retries continue.
//! - A verdict is applied with a guarded `UPDATE … WHERE av_status = <claimed value>` so a document
//!   decided or replaced while it was scanned is never overwritten. `INFECTED` quarantines: an
//!   `UPLOADED` document becomes `REJECTED` (reason `OTHER`, system note), one audit row
//!   `KYB_DOCUMENT_QUARANTINED`, one keyed P1 case `kyb-infected:<id>` and a neutral merchant
//!   notice that never names the detection. An `ACCEPTED` document keeps its review status.
//! - A clean first scan writes `KYB_DOCUMENT_SCANNED`.
//!
//! The document bytes and the object verdict are read/written through the injected
//! [`KybContentSource`] (`readForScan` / `applyScanVerdict` of the TypeScript object-storage SDK),
//! because the object-storage control plane is not part of `pg-objstore` yet.

#![forbid(unsafe_code)]

use std::time::Duration;

use async_trait::async_trait;
use pg_types::generated::enums::NotificationLang;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool, Row};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, UnixStream};
use tracing::{info, warn};
use uuid::Uuid;

use crate::cases::{
    raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput, MonitorPriority, SystemAudit,
};
use crate::notices::{queue_notice, NoticeAddressCipher, QueueNoticeInput};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

use super::common::sanitize_error_message;
use super::notify::kyb_document_quarantined_notice;

/// The TypeScript worker name.
pub const WORKER_NAME: &str = "KybScanWorker";

/// `CLAIM_LEASE_MS`: five minutes.
pub const CLAIM_LEASE_MS: i64 = 5 * 60 * 1_000;

/// `rescanDays` default.
pub const DEFAULT_RESCAN_DAYS: i64 = 30;
/// `maxAttempts` default.
pub const DEFAULT_MAX_ATTEMPTS: i32 = 8;
/// Retry base (`retryBaseMs` default).
pub const DEFAULT_RETRY_BASE_MS: i64 = 60_000;
/// Retry cap (`retryMaxMs` default).
pub const DEFAULT_RETRY_MAX_MS: i64 = 6 * 60 * 60 * 1_000;
/// Default clamd exchange timeout (`lib/kybScanner.ts` `timeoutMs`).
pub const DEFAULT_CLAMD_TIMEOUT_MS: u64 = 30_000;
/// INSTREAM chunk size.
pub const DEFAULT_CLAMD_CHUNK_SIZE: usize = 64 * 1024;
/// Largest reply read from the engine.
pub const DEFAULT_CLAMD_MAX_REPLY: usize = 4 * 1024;

/// `KybScannerError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannerError {
    pub message: String,
    pub retryable: bool,
}

impl ScannerError {
    #[must_use]
    pub fn new(message: impl Into<String>, retryable: bool) -> Self {
        Self {
            message: message.into(),
            retryable,
        }
    }
}

impl std::fmt::Display for ScannerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ScannerError {}

/// `KybScanVerdict.verdict`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanVerdict {
    Clean,
    Infected,
}

impl ScanVerdict {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "CLEAN",
            Self::Infected => "INFECTED",
        }
    }
}

/// Alias used by the object-storage port (`applyScanVerdict`).
pub type ScanObjectVerdict = ScanVerdict;

/// `KybScanVerdict`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanOutcome {
    pub verdict: ScanVerdict,
    pub engine: String,
    pub signature: Option<String>,
    pub threat: Option<String>,
}

/// `KybScanner`.
#[async_trait]
pub trait KybScanner: Send + Sync {
    fn engine(&self) -> &str;
    async fn scan(&self, bytes: &[u8]) -> Result<ScanOutcome, ScannerError>;
}

/// Reads the document bytes from the shared vault and keeps the object verdict in step.
#[async_trait]
pub trait KybContentSource: Send + Sync {
    async fn read_for_scan(&self, object_id: Uuid) -> Result<Vec<u8>, WorkerError>;
    async fn apply_scan_verdict(
        &self,
        object_id: Uuid,
        verdict: ScanObjectVerdict,
        signature: Option<&str>,
    ) -> Result<(), WorkerError>;
}

/// `ClamdEndpoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClamdEndpoint {
    SocketPath(String),
    HostPort { host: String, port: u16 },
}

/// `parseClamdEndpoint`.
pub fn parse_clamd_endpoint(value: &str) -> Result<ClamdEndpoint, String> {
    let text = value.trim();
    if text.is_empty() {
        return Err("KYB_CLAMD_ADDRESS is empty".to_owned());
    }
    if text.starts_with('/') {
        return Ok(ClamdEndpoint::SocketPath(text.to_owned()));
    }
    if let Some(path) = text.strip_prefix("unix:") {
        if path.is_empty() {
            return Err("KYB_CLAMD_ADDRESS has an empty socket path".to_owned());
        }
        return Ok(ClamdEndpoint::SocketPath(path.to_owned()));
    }
    let Some(separator) = text.rfind(':') else {
        return Err(format!(
            "KYB_CLAMD_ADDRESS must be a socket path or host:port, got \"{value}\""
        ));
    };
    if separator == 0 {
        return Err(format!(
            "KYB_CLAMD_ADDRESS must be a socket path or host:port, got \"{value}\""
        ));
    }
    let port = text[separator + 1..].parse::<u16>().ok();
    let Some(port) = port.filter(|port| *port >= 1) else {
        return Err(format!(
            "KYB_CLAMD_ADDRESS must be a socket path or host:port, got \"{value}\""
        ));
    };
    let host = text[..separator].trim_matches(|character| character == '[' || character == ']');
    if host.is_empty() {
        return Err(format!(
            "KYB_CLAMD_ADDRESS must be a socket path or host:port, got \"{value}\""
        ));
    }
    Ok(ClamdEndpoint::HostPort {
        host: host.to_owned(),
        port,
    })
}

/// `ClamdScanner`: `zINSTREAM` over a Unix socket or TCP, `zVERSION` for the signature set.
pub struct ClamdScanner {
    endpoint: ClamdEndpoint,
    timeout: Duration,
    chunk_size: usize,
    max_reply_bytes: usize,
}

impl ClamdScanner {
    #[must_use]
    pub fn new(endpoint: ClamdEndpoint) -> Self {
        Self {
            endpoint,
            timeout: Duration::from_millis(DEFAULT_CLAMD_TIMEOUT_MS),
            chunk_size: DEFAULT_CLAMD_CHUNK_SIZE,
            max_reply_bytes: DEFAULT_CLAMD_MAX_REPLY,
        }
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    #[must_use]
    pub fn with_chunk_size(mut self, chunk_size: usize) -> Self {
        self.chunk_size = chunk_size.max(1);
        self
    }

    #[must_use]
    pub fn with_max_reply_bytes(mut self, max_reply_bytes: usize) -> Self {
        self.max_reply_bytes = max_reply_bytes.max(1);
        self
    }

    async fn version(&self) -> Result<String, ScannerError> {
        let exchange = async {
            match &self.endpoint {
                ClamdEndpoint::SocketPath(path) => {
                    let mut stream = UnixStream::connect(path).await.map_err(|error| {
                        ScannerError::new(format!("clamd connection failed: {error}"), true)
                    })?;
                    stream.write_all(b"zVERSION\0").await.map_err(|error| {
                        ScannerError::new(format!("clamd write failed: {error}"), true)
                    })?;
                    self.read_line(&mut stream).await
                }
                ClamdEndpoint::HostPort { host, port } => {
                    let mut stream =
                        TcpStream::connect((host.as_str(), *port))
                            .await
                            .map_err(|error| {
                                ScannerError::new(format!("clamd connection failed: {error}"), true)
                            })?;
                    stream.write_all(b"zVERSION\0").await.map_err(|error| {
                        ScannerError::new(format!("clamd write failed: {error}"), true)
                    })?;
                    self.read_line(&mut stream).await
                }
            }
        };
        match tokio::time::timeout(self.timeout, exchange).await {
            Ok(result) => result,
            Err(_) => Err(ScannerError::new(
                format!(
                    "clamd did not answer within {} ms",
                    self.timeout.as_millis()
                ),
                true,
            )),
        }
    }

    async fn read_line<S>(&self, stream: &mut S) -> Result<String, ScannerError>
    where
        S: AsyncRead + Unpin,
    {
        let mut received: Vec<u8> = Vec::new();
        let mut buffer = [0_u8; 1024];
        loop {
            let read = stream.read(&mut buffer).await.map_err(|error| {
                ScannerError::new(format!("clamd connection failed: {error}"), true)
            })?;
            if read == 0 {
                break;
            }
            received.extend_from_slice(&buffer[..read]);
            if received.len() > self.max_reply_bytes {
                return Err(ScannerError::new(
                    "clamd reply is larger than expected",
                    true,
                ));
            }
            if buffer[..read].contains(&b'\n') || buffer[..read].contains(&0) {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&received).into_owned())
    }

    async fn exchange_instream(&self, bytes: &[u8]) -> Result<String, ScannerError> {
        match &self.endpoint {
            ClamdEndpoint::SocketPath(path) => {
                let mut stream = UnixStream::connect(path).await.map_err(|error| {
                    ScannerError::new(format!("clamd connection failed: {error}"), true)
                })?;
                self.write_instream(&mut stream, bytes).await?;
                self.read_all(&mut stream).await
            }
            ClamdEndpoint::HostPort { host, port } => {
                let mut stream =
                    TcpStream::connect((host.as_str(), *port))
                        .await
                        .map_err(|error| {
                            ScannerError::new(format!("clamd connection failed: {error}"), true)
                        })?;
                self.write_instream(&mut stream, bytes).await?;
                self.read_all(&mut stream).await
            }
        }
    }

    async fn write_instream<S>(&self, stream: &mut S, bytes: &[u8]) -> Result<(), ScannerError>
    where
        S: AsyncWrite + Unpin,
    {
        stream
            .write_all(b"zINSTREAM\0")
            .await
            .map_err(|error| ScannerError::new(format!("clamd write failed: {error}"), true))?;
        for chunk in bytes.chunks(self.chunk_size) {
            let length = u32::try_from(chunk.len())
                .map_err(|_| ScannerError::new("clamd stream chunk is too large", true))?;
            stream
                .write_all(&length.to_be_bytes())
                .await
                .map_err(|error| ScannerError::new(format!("clamd write failed: {error}"), true))?;
            stream
                .write_all(chunk)
                .await
                .map_err(|error| ScannerError::new(format!("clamd write failed: {error}"), true))?;
        }
        stream
            .write_all(&[0_u8; 4])
            .await
            .map_err(|error| ScannerError::new(format!("clamd write failed: {error}"), true))?;
        stream
            .flush()
            .await
            .map_err(|error| ScannerError::new(format!("clamd write failed: {error}"), true))
    }

    async fn read_all<S>(&self, stream: &mut S) -> Result<String, ScannerError>
    where
        S: AsyncRead + Unpin,
    {
        let mut received: Vec<u8> = Vec::new();
        let mut buffer = [0_u8; 512];
        loop {
            let read = stream.read(&mut buffer).await.map_err(|error| {
                ScannerError::new(format!("clamd connection failed: {error}"), true)
            })?;
            if read == 0 {
                break;
            }
            received.extend_from_slice(&buffer[..read]);
            if received.len() > self.max_reply_bytes {
                return Err(ScannerError::new(
                    "clamd reply is larger than expected",
                    true,
                ));
            }
        }
        Ok(String::from_utf8_lossy(&received).into_owned())
    }
}

#[async_trait]
impl KybScanner for ClamdScanner {
    fn engine(&self) -> &str {
        "clamd"
    }

    async fn scan(&self, bytes: &[u8]) -> Result<ScanOutcome, ScannerError> {
        let reply = match tokio::time::timeout(self.timeout, self.exchange_instream(bytes)).await {
            Ok(result) => result?,
            Err(_) => {
                return Err(ScannerError::new(
                    format!(
                        "clamd did not answer within {} ms",
                        self.timeout.as_millis()
                    ),
                    true,
                ))
            }
        };
        let (verdict, threat) = parse_clamd_reply(&reply)?;
        let signature = self.version().await.ok();
        Ok(ScanOutcome {
            verdict,
            engine: "clamd".to_owned(),
            signature,
            threat,
        })
    }
}

/// `parseClamdReply`: a verdict, or a thrown scanner error for every non-verdict reply.
pub fn parse_clamd_reply(reply: &str) -> Result<(ScanVerdict, Option<String>), ScannerError> {
    let line = reply.replace('\0', "");
    let line = line.trim();
    if line.is_empty() {
        return Err(ScannerError::new(
            "clamd closed the connection without a verdict",
            true,
        ));
    }
    if line == "OK" || line.ends_with(" OK") {
        return Ok((ScanVerdict::Clean, None));
    }
    if let Some(found) = line.strip_suffix("FOUND") {
        let found = found.trim();
        // `stream: <Name> FOUND` (or `<Name> FOUND`): the part after the first colon.
        let threat = match found.split_once(':') {
            Some((_prefix, name)) => name.trim(),
            None => found,
        };
        if !threat.is_empty() {
            let threat: String = threat.chars().take(200).collect();
            return Ok((ScanVerdict::Infected, Some(threat)));
        }
    }
    let retryable = !line.to_lowercase().contains("size limit");
    Err(ScannerError::new(
        format!(
            "clamd could not scan the file: {}",
            line.chars().take(200).collect::<String>()
        ),
        retryable,
    ))
}

/// The built-in content gate (`KYB_SCANNER_MODE=eicar`); it is NOT a malware engine.
#[derive(Debug, Default)]
pub struct BuiltinKybScanner;

const EICAR: &[u8] = b"EICAR-STANDARD-ANTIVIRUS-TEST-FILE";

/// `containsActiveContent` (`lib/kybScan.ts`).
#[must_use]
pub fn contains_active_content(bytes: &[u8]) -> bool {
    if bytes.len() >= 2 && bytes[0] == 0x4d && bytes[1] == 0x5a {
        return true;
    }
    if bytes.starts_with(b"\x7fELF") {
        return true;
    }
    if bytes.len() >= 2 && bytes[0] == b'#' && bytes[1] == b'!' {
        return true;
    }
    if bytes.len() >= 4 {
        let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if [
            0xfeed_face_u32,
            0xfeed_facf,
            0xcefa_edfe,
            0xcffa_edfe,
            0xcafe_babe,
        ]
        .contains(&magic)
        {
            return true;
        }
    }
    let text = String::from_utf8_lossy(bytes).to_lowercase();
    if text.starts_with("%pdf-") {
        for marker in [
            "/js",
            "/javascript",
            "/openaction",
            "/launch",
            "/richmedia",
            "/embeddedfile",
            "/xfa",
        ] {
            if let Some(index) = text.find(marker) {
                let boundary = text[index + marker.len()..]
                    .chars()
                    .next()
                    .map(|character| !character.is_alphanumeric() && character != '_')
                    .unwrap_or(true);
                if boundary {
                    return true;
                }
            }
        }
    }
    for needle in [
        "<script",
        "<html",
        "<!doctype html",
        "<svg",
        "<iframe",
        "<object",
        "<embed",
        "<?php",
        "javascript:",
    ] {
        if text.contains(needle) {
            return true;
        }
    }
    for handler in ["onload", "onerror", "onclick"] {
        let mut from = 0;
        while let Some(index) = text[from..].find(handler) {
            let absolute = from + index;
            let word_boundary = if absolute == 0 {
                true
            } else {
                text[..absolute]
                    .chars()
                    .next_back()
                    .map(|character| !character.is_alphanumeric() && character != '_')
                    .unwrap_or(true)
            };
            if word_boundary {
                let rest = &text[absolute + handler.len()..];
                if rest.trim_start().starts_with('=') {
                    return true;
                }
            }
            from = absolute + handler.len();
        }
    }
    false
}

#[async_trait]
impl KybScanner for BuiltinKybScanner {
    fn engine(&self) -> &str {
        "builtin"
    }

    async fn scan(&self, bytes: &[u8]) -> Result<ScanOutcome, ScannerError> {
        let infected = bytes.windows(EICAR.len()).any(|window| window == EICAR)
            || contains_active_content(bytes);
        Ok(ScanOutcome {
            verdict: if infected {
                ScanVerdict::Infected
            } else {
                ScanVerdict::Clean
            },
            engine: "builtin".to_owned(),
            signature: None,
            threat: infected.then(|| "BuiltinContentGate".to_owned()),
        })
    }
}

/// `createKybScanner`: the scanner the deployment configured, or `None`.
pub fn create_kyb_scanner(
    mode: Option<&str>,
    clamd_address: Option<&str>,
    timeout_ms: Option<u64>,
) -> Result<Option<std::sync::Arc<dyn KybScanner>>, String> {
    match mode {
        Some("clamd") => {
            let address = clamd_address
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| "KYB_SCANNER_MODE=clamd requires KYB_CLAMD_ADDRESS".to_owned())?;
            let endpoint = parse_clamd_endpoint(address)?;
            let timeout =
                Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_CLAMD_TIMEOUT_MS).max(1));
            Ok(Some(std::sync::Arc::new(
                ClamdScanner::new(endpoint).with_timeout(timeout),
            )))
        }
        Some("eicar") => Ok(Some(std::sync::Arc::new(BuiltinKybScanner))),
        _ => Ok(None),
    }
}

/// `KybScanWorkerDeps` (the configuration half).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KybScanConfig {
    pub interval_ms: u64,
    pub batch_size: i64,
    /// Re-scan CLEAN documents older than this many days; 0 disables re-scanning.
    pub rescan_days: i64,
    /// Consecutive failed attempts after which one P2 case is opened.
    pub max_attempts: i32,
    pub retry_base_ms: i64,
    pub retry_max_ms: i64,
    /// Restricts the worker to these merchants (tests that share a database).
    pub merchant_ids: Option<Vec<Uuid>>,
}

impl Default for KybScanConfig {
    fn default() -> Self {
        Self {
            interval_ms: 60_000,
            batch_size: 20,
            rescan_days: DEFAULT_RESCAN_DAYS,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            retry_base_ms: DEFAULT_RETRY_BASE_MS,
            retry_max_ms: DEFAULT_RETRY_MAX_MS,
            merchant_ids: None,
        }
    }
}

/// What one tick did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KybScanSummary {
    pub scanned: u64,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone)]
struct ClaimedDocument {
    id: Uuid,
    merchant_id: Uuid,
    doc_type: String,
    status: String,
    av_status: String,
    attempts: i32,
    uploaded_by: Option<Uuid>,
    storage_object_id: Option<Uuid>,
}

/// AUTO-06: scans PENDING KYB documents and re-scans stale CLEAN ones, fail closed.
pub struct KybScanWorker {
    pool: PgPool,
    config: KybScanConfig,
    scanner: Option<std::sync::Arc<dyn KybScanner>>,
    content: Option<std::sync::Arc<dyn KybContentSource>>,
    notice_cipher: Option<std::sync::Arc<dyn NoticeAddressCipher>>,
    /// Merchant/admin contacts for the notices of one tick (a merchant usually uploads several
    /// documents in the same batch).
    merchant_cache: crate::notices::MerchantContactCache,
}

impl KybScanWorker {
    pub fn new(
        pool: PgPool,
        config: KybScanConfig,
        scanner: Option<std::sync::Arc<dyn KybScanner>>,
        content: Option<std::sync::Arc<dyn KybContentSource>>,
        notice_cipher: Option<std::sync::Arc<dyn NoticeAddressCipher>>,
    ) -> Self {
        Self {
            pool,
            config,
            scanner,
            content,
            notice_cipher,
            merchant_cache: crate::notices::MerchantContactCache::new(),
        }
    }

    #[must_use]
    pub fn scanner_engine(&self) -> Option<&str> {
        self.scanner.as_deref().map(|scanner| scanner.engine())
    }

    pub async fn tick_once(&self) -> Result<KybScanSummary, WorkerError> {
        if self.scanner.is_none() {
            return Ok(KybScanSummary::default());
        }
        if self.config.batch_size < 1 {
            return Err(WorkerError::Failed(
                "KybScanWorker: batchSize must be positive".to_owned(),
            ));
        }
        self.merchant_cache.clear();
        let now = crate::db::now_utc();
        let mut summary = KybScanSummary::default();
        for kind in ["PENDING", "CLEAN"] {
            if kind == "CLEAN" && self.config.rescan_days <= 0 {
                continue;
            }
            let documents = self.claim(kind, now).await?;
            for document in documents {
                summary.scanned += 1;
                if let Some(error) = self.scan_one(&document, now).await {
                    summary.failures.push(error);
                }
            }
        }
        if !summary.failures.is_empty() {
            let first = summary.failures.first().cloned().unwrap_or_default();
            return Err(WorkerError::Failed(format!(
                "KybScanWorker: {} scan(s) failed ({first})",
                summary.failures.len()
            )));
        }
        Ok(summary)
    }

    async fn claim(
        &self,
        kind: &str,
        now: chrono::NaiveDateTime,
    ) -> Result<Vec<ClaimedDocument>, WorkerError> {
        let lease = now + chrono::Duration::milliseconds(CLAIM_LEASE_MS);
        let cutoff = now - chrono::Duration::days(self.config.rescan_days.max(0));
        let mut params = 3;
        let eligible = if kind == "PENDING" {
            "av_status = 'PENDING' AND (av_next_scan_at IS NULL OR av_next_scan_at <= $1)"
        } else {
            params += 1;
            "av_status = 'CLEAN' AND (av_next_scan_at IS NULL OR av_next_scan_at <= $1) \
             AND (av_scanned_at IS NULL OR av_scanned_at < $4::timestamp)"
        };
        let order = if kind == "PENDING" {
            "created_at ASC"
        } else {
            "av_scanned_at ASC NULLS FIRST, created_at ASC"
        };
        let scoped = self
            .config
            .merchant_ids
            .as_ref()
            .is_some_and(|ids| !ids.is_empty());
        let scope = if scoped {
            params += 1;
            format!(" AND merchant_id = ANY(${params}::uuid[])")
        } else {
            String::new()
        };
        let sql = format!(
            "WITH target AS (SELECT id FROM kyb_documents WHERE {eligible}{scope} ORDER BY {order} \
             LIMIT $2 FOR UPDATE SKIP LOCKED) \
             UPDATE kyb_documents d SET av_next_scan_at = $3, av_scan_attempts = d.av_scan_attempts + 1, \
               updated_at = $1 FROM target t WHERE d.id = t.id \
             RETURNING d.id, d.merchant_id, d.doc_type::text AS doc_type, d.status::text AS status, \
               d.av_status::text AS av_status, d.av_scan_attempts AS attempts, d.uploaded_by, \
               d.storage_object_id"
        );
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?;
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()))
            .bind(now)
            .bind(self.config.batch_size)
            .bind(lease);
        if kind == "CLEAN" {
            query = query.bind(cutoff);
        }
        if scoped {
            query = query.bind(self.config.merchant_ids.clone().unwrap_or_default());
        }
        let rows = query
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?;
        let mut documents = Vec::with_capacity(rows.len());
        for row in &rows {
            documents.push(ClaimedDocument {
                id: row
                    .try_get("id")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                merchant_id: row
                    .try_get("merchant_id")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                doc_type: row
                    .try_get("doc_type")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                status: row
                    .try_get("status")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                av_status: row
                    .try_get("av_status")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                attempts: row
                    .try_get("attempts")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                uploaded_by: row
                    .try_get("uploaded_by")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
                storage_object_id: row
                    .try_get("storage_object_id")
                    .map_err(|error| WorkerError::Failed(format!("kyb scan claim: {error}")))?,
            });
        }
        Ok(documents)
    }

    /// Returns an error summary when the SCANNER failed and the document was scheduled for a retry.
    async fn scan_one(
        &self,
        document: &ClaimedDocument,
        claimed_at: chrono::NaiveDateTime,
    ) -> Option<String> {
        let scanner = self.scanner.as_ref()?;
        let bytes = match self.read_bytes(document).await {
            Ok(bytes) => bytes,
            Err(error) => {
                let message = sanitize_error_message(&error.to_string());
                if let Err(failure) = self.record_failure(document, &message, claimed_at).await {
                    warn!(
                        document = %document.id,
                        error = %sanitize_error_message(&failure.to_string()),
                        "KybScanWorker: could not record a scan failure"
                    );
                }
                warn!(document = %document.id, attempt = document.attempts, error = %message, "KybScanWorker: scan failed");
                // The missing object-storage content is a non-retryable scanner error in
                // TypeScript: it is recorded and escalated, but it is not a scanner failure.
                return if message.contains("no shared object-storage content") {
                    None
                } else {
                    Some(message)
                };
            }
        };
        match scanner.scan(&bytes).await {
            Ok(outcome) => match self.apply_verdict(document, &outcome).await {
                Ok(()) => None,
                Err(error) => {
                    let message = sanitize_error_message(&error.to_string());
                    if let Err(failure) = self.record_failure(document, &message, claimed_at).await
                    {
                        warn!(
                            document = %document.id,
                            error = %sanitize_error_message(&failure.to_string()),
                            "KybScanWorker: could not record a scan failure"
                        );
                    }
                    Some(message)
                }
            },
            Err(error) => {
                let message = sanitize_error_message(&error.message);
                if let Err(failure) = self.record_failure(document, &message, claimed_at).await {
                    warn!(
                        document = %document.id,
                        error = %sanitize_error_message(&failure.to_string()),
                        "KybScanWorker: could not record a scan failure"
                    );
                }
                warn!(document = %document.id, attempt = document.attempts, error = %message, "KybScanWorker: scan failed");
                if error.retryable {
                    Some(message)
                } else {
                    None
                }
            }
        }
    }

    async fn read_bytes(&self, document: &ClaimedDocument) -> Result<Vec<u8>, WorkerError> {
        let Some(content) = self.content.as_ref() else {
            return Err(WorkerError::Failed(
                "the document has no shared object-storage content to scan".to_owned(),
            ));
        };
        if let Some(object_id) = document.storage_object_id {
            return content.read_for_scan(object_id).await;
        }
        let stored: Option<Uuid> =
            sqlx::query_scalar("SELECT storage_object_id FROM kyb_documents WHERE id = $1 LIMIT 1")
                .bind(document.id)
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb scan content: {error}")))?
                .flatten();
        match stored {
            Some(object_id) => content.read_for_scan(object_id).await,
            None => Err(WorkerError::Failed(
                "the document has no shared object-storage content to scan".to_owned(),
            )),
        }
    }

    async fn apply_verdict(
        &self,
        document: &ClaimedDocument,
        outcome: &ScanOutcome,
    ) -> Result<(), WorkerError> {
        if let (Some(object_id), Some(content)) =
            (document.storage_object_id, self.content.as_ref())
        {
            let signature = if outcome.verdict == ScanVerdict::Infected {
                outcome
                    .signature
                    .as_deref()
                    .or(outcome.threat.as_deref())
                    .or(Some(outcome.engine.as_str()))
            } else {
                None
            };
            if let Err(error) = content
                .apply_scan_verdict(object_id, outcome.verdict, signature)
                .await
            {
                let message = error.to_string();
                if !(message.contains("PURGED")
                    || message.contains("NOT_FOUND")
                    || message.contains("QUARANTINE_REJECTED"))
                {
                    return Err(error);
                }
            }
        }
        let now = crate::db::now_utc();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan verdict: {error}")))?;
        let updated = sqlx::query(
            "UPDATE kyb_documents SET av_status = $2::\"AvStatus\", av_scanned_at = $3, av_engine = $4, \
               av_signature = $5, av_scan_attempts = 0, av_next_scan_at = NULL, av_last_error = NULL, \
               updated_at = $3, \
               status = CASE WHEN $2 = 'INFECTED' AND status = 'UPLOADED' THEN 'REJECTED'::\"KybDocumentStatus\" ELSE status END, \
               rejection_reason_code = CASE WHEN $2 = 'INFECTED' AND status = 'UPLOADED' THEN 'OTHER' ELSE rejection_reason_code END, \
               review_notes = CASE WHEN $2 = 'INFECTED' AND status = 'UPLOADED' \
                 THEN 'Rejected automatically: the malware scan flagged this file.' ELSE review_notes END, \
               status_changed_at = CASE WHEN $2 = 'INFECTED' AND status = 'UPLOADED' THEN $3 ELSE status_changed_at END \
             WHERE id = $1 AND av_status = $6::\"AvStatus\" RETURNING status::text AS status",
        )
        .bind(document.id)
        .bind(outcome.verdict.as_str())
        .bind(now)
        .bind(&outcome.engine)
        .bind(outcome.signature.as_deref())
        .bind(&document.av_status)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb scan verdict: {error}")))?;
        let Some(row) = updated else {
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb scan verdict: {error}")))?;
            return Ok(());
        };
        let final_status: String = row
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("kyb scan verdict: {error}")))?;
        if outcome.verdict != ScanVerdict::Infected {
            if document.av_status == "PENDING" {
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "KYB_DOCUMENT_SCANNED",
                        "KYB_DOCUMENT",
                        &document.id.to_string(),
                        json!({ "avStatus": "PENDING" }),
                        json!({
                            "avStatus": "CLEAN",
                            "engine": outcome.engine,
                            "signature": outcome.signature,
                        }),
                    ),
                )
                .await?;
            }
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb scan verdict: {error}")))?;
            return Ok(());
        }
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "KYB_DOCUMENT_QUARANTINED",
                "KYB_DOCUMENT",
                &document.id.to_string(),
                json!({ "avStatus": document.av_status, "status": document.status }),
                json!({
                    "avStatus": "INFECTED",
                    "status": final_status,
                    "engine": outcome.engine,
                    "signature": outcome.signature,
                    "threat": outcome.threat,
                    "merchantId": document.merchant_id,
                    "rescan": document.av_status == "CLEAN",
                }),
            ),
        )
        .await?;
        let notes = format!(
            "KYB document {} ({}, merchant {}) was flagged by {}{}{}. It is quarantined (not downloadable). {}\
             Ask the merchant for a replacement.",
            document.id,
            document.doc_type,
            document.merchant_id,
            outcome.engine,
            outcome
                .threat
                .as_deref()
                .map(|threat| format!(" ({threat})"))
                .unwrap_or_default(),
            if document.av_status == "CLEAN" {
                " on a re-scan; it had been clean before"
            } else {
                ""
            },
            if final_status == "ACCEPTED" {
                "It was ACCEPTED: decide whether the merchant's KYB still stands. "
            } else {
                ""
            }
        );
        let subject_key = format!("kyb-infected:{}", document.id);
        raise_keyed_case(
            &mut tx,
            &KeyedCaseInput {
                kind: CaseKind::ManualReview,
                priority: MonitorPriority::P1,
                subject_key: &subject_key,
                attempt_id: None,
                reconciliation_item_id: None,
                notes: &notes,
                sla_hours: 4,
                now,
                dedupe_on_attempt: false,
                title: None,
            },
        )
        .await?;
        if final_status == "REJECTED" {
            if let Some(uploaded_by) = document.uploaded_by {
                let definition = kyb_document_quarantined_notice();
                let event_key = format!("kyb-quarantined:{}", document.id);
                queue_notice(
                    &mut tx,
                    &QueueNoticeInput {
                        definition: &definition,
                        event_key: &event_key,
                        payload: json!({
                            "docType": document.doc_type.replace('_', " ").to_lowercase(),
                        }),
                        user_id: Some(uploaded_by),
                        merchant_id: Some(document.merchant_id),
                        channels: None,
                        lang: NotificationLang::En,
                        cipher: self.notice_cipher.as_deref(),
                        merchant_cache: Some(&self.merchant_cache),
                    },
                )
                .await?;
            }
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan verdict: {error}")))?;
        info!(document = %document.id, "KybScanWorker: quarantined an infected document");
        Ok(())
    }

    async fn record_failure(
        &self,
        document: &ClaimedDocument,
        message: &str,
        now: chrono::NaiveDateTime,
    ) -> Result<(), WorkerError> {
        let lower = message.to_lowercase();
        let retryable = !message.contains("no stored content") && !lower.contains("size limit");
        let exponent = u32::try_from((document.attempts - 1).max(0))
            .unwrap_or(0)
            .min(31);
        let delay = self
            .config
            .retry_base_ms
            .saturating_mul(1_i64.checked_shl(exponent).unwrap_or(i64::MAX))
            .min(self.config.retry_max_ms.max(0));
        let next_scan_at = now
            + chrono::Duration::milliseconds(if retryable {
                delay
            } else {
                self.config.retry_max_ms.max(0)
            });
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan failure: {error}")))?;
        let bounded: String = message.chars().take(500).collect();
        sqlx::query(
            "UPDATE kyb_documents SET av_last_error = $2, av_next_scan_at = $3, updated_at = $4 \
             WHERE id = $1",
        )
        .bind(document.id)
        .bind(&bounded)
        .bind(next_scan_at)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb scan failure: {error}")))?;
        if document.attempts >= self.config.max_attempts.max(1) || !retryable {
            let notes = format!(
                "KYB document {} ({}, merchant {}) could not be scanned after {} attempt(s): {}.{}",
                document.id,
                document.doc_type,
                document.merchant_id,
                document.attempts,
                bounded,
                if document.av_status == "PENDING" {
                    " It stays PENDING and cannot be reviewed until a scan succeeds."
                } else {
                    " Its previous CLEAN verdict stands."
                }
            );
            let subject_key = format!("kyb-scan-failed:{}", document.id);
            raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P2,
                    subject_key: &subject_key,
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: 24,
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb scan failure: {error}")))
    }
}

#[async_trait]
impl Worker for KybScanWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(1))
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        let summary = self.tick_once().await?;
        if summary.scanned == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(summary.scanned))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_parse_like_the_typescript_helper() {
        assert_eq!(
            parse_clamd_endpoint("/run/clamav/clamd.ctl").expect("socket"),
            ClamdEndpoint::SocketPath("/run/clamav/clamd.ctl".to_owned())
        );
        assert_eq!(
            parse_clamd_endpoint("unix:/tmp/clamd.sock").expect("unix"),
            ClamdEndpoint::SocketPath("/tmp/clamd.sock".to_owned())
        );
        assert_eq!(
            parse_clamd_endpoint("[::1]:3310").expect("ipv6"),
            ClamdEndpoint::HostPort {
                host: "::1".to_owned(),
                port: 3310
            }
        );
        for invalid in ["", "127.0.0.1", ":3310", "host:0", "host:99999"] {
            assert!(parse_clamd_endpoint(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn clamd_replies_map_to_verdicts() {
        assert_eq!(
            parse_clamd_reply("stream: OK\0").expect("clean").0,
            ScanVerdict::Clean
        );
        let infected = parse_clamd_reply("stream: Eicar-Signature FOUND\0").expect("infected");
        assert_eq!(infected.0, ScanVerdict::Infected);
        assert_eq!(infected.1.as_deref(), Some("Eicar-Signature"));
        let limit = parse_clamd_reply("INSTREAM size limit exceeded. ERROR").expect_err("limit");
        assert!(!limit.retryable);
        let other = parse_clamd_reply("some error. ERROR").expect_err("error");
        assert!(other.retryable);
        assert!(parse_clamd_reply("").is_err());
    }

    #[tokio::test]
    async fn the_builtin_gate_flags_eicar_and_active_content() {
        let scanner = BuiltinKybScanner;
        let clean = scanner
            .scan(b"ordinary invoice pdf bytes")
            .await
            .expect("clean");
        assert_eq!(clean.verdict, ScanVerdict::Clean);
        let eicar = scanner
            .scan(b"prefix EICAR-STANDARD-ANTIVIRUS-TEST-FILE suffix")
            .await
            .expect("eicar");
        assert_eq!(eicar.verdict, ScanVerdict::Infected);
        for sample in [
            b"<html><script>alert(1)</script></html>".as_slice(),
            b"%PDF-1.7 /OpenAction 3 0 R".as_slice(),
            b"\x7fELF\x02\x01".as_slice(),
            b"\x4d\x5a\x90\x00".as_slice(),
            b"<svg onload = alert(1)>".as_slice(),
            b"<?php echo 1; ?>".as_slice(),
        ] {
            let outcome = scanner.scan(sample).await.expect("scan");
            assert_eq!(outcome.verdict, ScanVerdict::Infected, "{sample:?}");
        }
        assert!(!contains_active_content(b"hello onload without assignment"));
    }

    #[test]
    fn scanner_factory_matches_the_environment_modes() {
        assert!(create_kyb_scanner(None, None, None)
            .expect("none")
            .is_none());
        assert!(create_kyb_scanner(Some("disabled"), None, None)
            .expect("disabled")
            .is_none());
        assert!(create_kyb_scanner(Some("eicar"), None, None)
            .expect("eicar")
            .is_some());
        assert!(create_kyb_scanner(Some("clamd"), None, None).is_err());
        assert!(
            create_kyb_scanner(Some("clamd"), Some("127.0.0.1:3310"), Some(5_000))
                .expect("clamd")
                .is_some()
        );
    }

    #[test]
    fn the_defaults_match_the_typescript_worker() {
        let config = KybScanConfig::default();
        assert_eq!(config.interval_ms, 60_000);
        assert_eq!(config.batch_size, 20);
        assert_eq!(config.rescan_days, 30);
        assert_eq!(config.max_attempts, 8);
        assert_eq!(config.retry_base_ms, 60_000);
        assert_eq!(config.retry_max_ms, 6 * 60 * 60 * 1_000);
        assert!(config.merchant_ids.is_none());
    }
}
