//! S-OPS-02: Reusable loopback-only Prometheus `/metrics` listener and HTTP metrics registry.
//!
//! Rust-only additive observability module shared by `core-rs` and the edge services
//! (`admin-edge`, `merchant-edge`, `checkout-edge`). `METRICS_BIND` is disabled unless configured,
//! and any non-loopback address is refused before a socket is opened:
//!
//! ```text
//! METRICS_BIND_NOT_LOOPBACK: 0.0.0.0:9100 is not a loopback address
//! ```
//!
//! The registry is lock-free on the request hot path (`observe` uses only relaxed atomics) and
//! formats Prometheus text exposition format `0.0.4` (`text/plain; version=0.0.4; charset=utf-8`).
//! Per-route labels are intentionally omitted to avoid unbounded cardinality.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::RwLock;

/// Environment variable that enables the loopback `/metrics` listener when non-empty.
pub const METRICS_BIND_ENV: &str = "METRICS_BIND";

/// Prometheus text exposition format `0.0.4` MIME type.
pub const PROMETHEUS_CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Default millisecond upper bounds for the HTTP request duration histogram.
pub const DEFAULT_DURATION_BUCKETS_MS: &[f64] = &[
    1.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0,
];

/// Maximum HTTP request head accepted by the loopback metrics listener before returning `400`.
const MAX_REQUEST_BYTES: usize = 8 * 1024;

/// Read/write timeout applied to each accepted scrape connection.
const SCRAPE_IO_TIMEOUT: Duration = Duration::from_secs(2);

/// Why the loopback metrics listener could not be bound or started.
#[derive(Debug, thiserror::Error)]
pub enum MetricsBindError {
    /// The configured address is not a loopback IP address.
    #[error("METRICS_BIND_NOT_LOOPBACK: {0} is not a loopback address")]
    NotLoopback(String),
    /// The configured address is not a valid `ip:port` literal.
    #[error("METRICS_BIND_INVALID: {0}")]
    Invalid(String),
    /// Binding the loopback listener or spawning the background thread failed.
    #[error("METRICS_BIND_IO: {0}")]
    Io(#[from] io::Error),
}

/// Parse an optional `METRICS_BIND` value, trimming whitespace and treating empty strings as unset.
#[must_use]
pub fn parse_metrics_bind(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Read `METRICS_BIND` from the process environment. Returns `None` when unset or blank.
#[must_use]
pub fn metrics_bind_from_env() -> Option<String> {
    parse_metrics_bind(std::env::var(METRICS_BIND_ENV).ok().as_deref())
}

/// Parse and enforce the loopback-only rule on a `METRICS_BIND` value.
///
/// Hostnames (including `localhost`) are rejected with [`MetricsBindError::Invalid`] so the rule
/// is enforced strictly on the exact IP literal that binds.
///
/// # Errors
/// Returns [`MetricsBindError::Invalid`] for a non-socket-address value and
/// [`MetricsBindError::NotLoopback`] when the IP is not a loopback address (`127.0.0.0/8` or `::1`).
pub fn validate_loopback_bind(bind: &str) -> Result<SocketAddr, MetricsBindError> {
    let address: SocketAddr = bind
        .trim()
        .parse()
        .map_err(|_| MetricsBindError::Invalid(bind.to_owned()))?;
    if !address.ip().is_loopback() {
        return Err(MetricsBindError::NotLoopback(bind.to_owned()));
    }
    Ok(address)
}

/// A typed numeric sample value for Prometheus text exposition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MetricValue {
    /// Exact unsigned integer value.
    Uint(u64),
    /// Exact signed integer value.
    Int(i64),
    /// Floating-point value (`NaN`, `+Inf`, `-Inf` rendered per Prometheus 0.0.4).
    Float(f64),
}

impl MetricValue {
    /// Render the numeric value in Prometheus text exposition format `0.0.4`.
    #[must_use]
    pub fn render(self) -> String {
        match self {
            Self::Uint(value) => value.to_string(),
            Self::Int(value) => value.to_string(),
            Self::Float(value) => format_prometheus_f64(value),
        }
    }
}

/// A single gauge sample returned by a custom gauge collector callback.
#[derive(Debug, Clone, PartialEq)]
pub struct GaugeSample {
    /// Prometheus metric name.
    pub name: String,
    /// Human-readable `# HELP` docstring.
    pub help: String,
    /// Optional label `(key, value)` pairs.
    pub labels: Vec<(String, String)>,
    /// Current gauge value.
    pub value: MetricValue,
}

impl GaugeSample {
    /// Create a gauge sample with an exact unsigned integer value.
    #[must_use]
    pub fn uint(name: impl Into<String>, help: impl Into<String>, value: u64) -> Self {
        Self {
            name: name.into(),
            help: help.into(),
            labels: Vec::new(),
            value: MetricValue::Uint(value),
        }
    }

    /// Create a gauge sample with an exact signed integer value.
    #[must_use]
    pub fn int(name: impl Into<String>, help: impl Into<String>, value: i64) -> Self {
        Self {
            name: name.into(),
            help: help.into(),
            labels: Vec::new(),
            value: MetricValue::Int(value),
        }
    }

    /// Create a gauge sample with a floating-point value.
    #[must_use]
    pub fn float(name: impl Into<String>, help: impl Into<String>, value: f64) -> Self {
        Self {
            name: name.into(),
            help: help.into(),
            labels: Vec::new(),
            value: MetricValue::Float(value),
        }
    }

    /// Attach a label pair to this gauge sample.
    #[must_use]
    pub fn with_label(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.labels.push((key.into(), value.into()));
        self
    }
}

/// Lock-free millisecond latency histogram backed by disjoint atomic bucket counters.
///
/// Observations increment only the first matching bucket (or the overflow counter), and cumulative
/// bucket totals are summed at render time so concurrent scrapes always see monotonic buckets with
/// `bucket{le="+Inf"} == count`.
#[derive(Debug)]
pub struct LatencyHistogram {
    bounds: Vec<f64>,
    buckets: Vec<AtomicU64>,
    overflow: AtomicU64,
    sum_us: AtomicU64,
}

impl LatencyHistogram {
    /// Create a histogram with the given upper bounds (in milliseconds).
    ///
    /// Non-finite and negative bounds are dropped; remaining bounds are sorted and deduplicated.
    #[must_use]
    pub fn new(bounds: Vec<f64>) -> Self {
        let mut clean: Vec<f64> = bounds
            .into_iter()
            .filter(|bound| bound.is_finite() && *bound >= 0.0)
            .collect();
        clean.sort_by(f64::total_cmp);
        clean.dedup_by(|left, right| left.total_cmp(right).is_eq());
        let buckets = clean.iter().map(|_| AtomicU64::new(0)).collect();
        Self {
            bounds: clean,
            buckets,
            overflow: AtomicU64::new(0),
            sum_us: AtomicU64::new(0),
        }
    }

    /// Record one latency observation in milliseconds.
    pub fn observe_ms(&self, duration_ms: f64) {
        let ms = if duration_ms.is_finite() {
            duration_ms.max(0.0)
        } else {
            0.0
        };
        let micros = (ms * 1_000.0).round().min(u64::MAX as f64) as u64;
        self.sum_us.fetch_add(micros, Ordering::Relaxed);
        match self.bounds.iter().position(|bound| ms <= *bound) {
            Some(index) => {
                self.buckets[index].fetch_add(1, Ordering::Relaxed);
            }
            None => {
                self.overflow.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Render the histogram family (`_bucket`, `_sum`, `_count`) into `out`.
    pub fn render(&self, out: &mut String, name: &str, help: &str) {
        let _ = writeln!(out, "# HELP {name} {}", escape_help(help));
        let _ = writeln!(out, "# TYPE {name} histogram");
        let mut cumulative: u64 = 0;
        for (bound, counter) in self.bounds.iter().zip(&self.buckets) {
            cumulative = cumulative.saturating_add(counter.load(Ordering::Relaxed));
            let _ = writeln!(
                out,
                "{name}_bucket{{le=\"{}\"}} {cumulative}",
                format_prometheus_f64(*bound)
            );
        }
        let total = cumulative.saturating_add(self.overflow.load(Ordering::Relaxed));
        let sum_us = self.sum_us.load(Ordering::Relaxed);
        let _ = writeln!(out, "{name}_bucket{{le=\"+Inf\"}} {total}");
        let _ = writeln!(
            out,
            "{name}_sum {}",
            format_prometheus_f64(sum_us as f64 / 1_000.0)
        );
        let _ = writeln!(out, "{name}_count {total}");
    }
}

#[derive(Debug)]
struct NamedCounter {
    name: String,
    help: String,
    value: Arc<AtomicU64>,
}

type GaugeCollector = Arc<dyn Fn() -> Vec<GaugeSample> + Send + Sync>;

/// Process-wide HTTP metrics registry with atomic counters, a duration histogram, and custom
/// gauge callbacks.
pub struct HttpMetricsRegistry {
    prefix: String,
    started: Instant,
    requests_total: AtomicU64,
    responses_2xx: AtomicU64,
    responses_3xx: AtomicU64,
    responses_4xx: AtomicU64,
    responses_5xx: AtomicU64,
    duration_ms: LatencyHistogram,
    custom_counters: RwLock<Vec<NamedCounter>>,
    gauge_collectors: RwLock<Vec<GaugeCollector>>,
}

impl std::fmt::Debug for HttpMetricsRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpMetricsRegistry")
            .field("prefix", &self.prefix)
            .field(
                "requests_total",
                &self.requests_total.load(Ordering::Relaxed),
            )
            .field("custom_counters", &self.custom_counters.read().len())
            .field("gauge_collectors", &self.gauge_collectors.read().len())
            .finish()
    }
}

impl HttpMetricsRegistry {
    /// Create a new registry with the service metric prefix (e.g. `"pg_core"`, `"pg_admin_edge"`).
    #[must_use]
    pub fn new(prefix: impl AsRef<str>) -> Self {
        Self::with_duration_buckets(prefix, DEFAULT_DURATION_BUCKETS_MS.to_vec())
    }

    /// Create a new registry with custom millisecond histogram buckets.
    #[must_use]
    pub fn with_duration_buckets(prefix: impl AsRef<str>, buckets: Vec<f64>) -> Self {
        Self {
            prefix: sanitize_metric_prefix(prefix.as_ref()),
            started: Instant::now(),
            requests_total: AtomicU64::new(0),
            responses_2xx: AtomicU64::new(0),
            responses_3xx: AtomicU64::new(0),
            responses_4xx: AtomicU64::new(0),
            responses_5xx: AtomicU64::new(0),
            duration_ms: LatencyHistogram::new(buckets),
            custom_counters: RwLock::new(Vec::new()),
            gauge_collectors: RwLock::new(Vec::new()),
        }
    }

    /// The sanitized Prometheus metric prefix for this registry.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Record one completed HTTP response.
    pub fn observe(&self, status: u16, duration_ms: f64) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        self.duration_ms.observe_ms(duration_ms);
        match status {
            200..=299 => &self.responses_2xx,
            300..=399 => &self.responses_3xx,
            400..=499 => &self.responses_4xx,
            _ => &self.responses_5xx,
        }
        .fetch_add(1, Ordering::Relaxed);
    }

    /// Total observed HTTP responses since startup.
    #[must_use]
    pub fn requests_total(&self) -> u64 {
        self.requests_total.load(Ordering::Relaxed)
    }

    /// Process uptime in whole seconds since this registry was constructed.
    #[must_use]
    pub fn uptime_seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// Register an additional lock-free atomic counter and return its handle.
    #[must_use]
    pub fn register_counter(
        &self,
        name: impl Into<String>,
        help: impl Into<String>,
    ) -> Arc<AtomicU64> {
        let value = Arc::new(AtomicU64::new(0));
        self.custom_counters.write().push(NamedCounter {
            name: name.into(),
            help: help.into(),
            value: Arc::clone(&value),
        });
        value
    }

    /// Register a custom callback producing one or more [`GaugeSample`] values on each scrape.
    pub fn register_gauge_collector(
        &self,
        collector: impl Fn() -> Vec<GaugeSample> + Send + Sync + 'static,
    ) {
        self.gauge_collectors.write().push(Arc::new(collector));
    }

    /// Register a single-series gauge callback evaluated on each scrape.
    pub fn register_gauge(
        &self,
        name: impl Into<String>,
        help: impl Into<String>,
        callback: impl Fn() -> MetricValue + Send + Sync + 'static,
    ) {
        let name = name.into();
        let help = help.into();
        self.register_gauge_collector(move || {
            vec![GaugeSample {
                name: name.clone(),
                help: help.clone(),
                labels: Vec::new(),
                value: callback(),
            }]
        });
    }

    /// Render all HTTP counters, the duration histogram, uptime, custom counters, and custom
    /// gauges in Prometheus text exposition format `0.0.4`.
    #[must_use]
    pub fn render(&self) -> String {
        let p = &self.prefix;
        let requests = self.requests_total.load(Ordering::Relaxed);
        let uptime = self.started.elapsed().as_secs();
        let mut out = String::with_capacity(1024);

        let _ = writeln!(
            out,
            "# HELP {p}_http_requests_total Responses served by this service."
        );
        let _ = writeln!(out, "# TYPE {p}_http_requests_total counter");
        let _ = writeln!(out, "{p}_http_requests_total {requests}");

        self.duration_ms.render(
            &mut out,
            &format!("{p}_http_request_duration_ms"),
            "Response duration distribution in milliseconds.",
        );

        let _ = writeln!(
            out,
            "# HELP {p}_http_responses_total Responses by HTTP status class."
        );
        let _ = writeln!(out, "# TYPE {p}_http_responses_total counter");
        for (class, counter) in [
            ("2xx", &self.responses_2xx),
            ("3xx", &self.responses_3xx),
            ("4xx", &self.responses_4xx),
            ("5xx", &self.responses_5xx),
        ] {
            let _ = writeln!(
                out,
                "{p}_http_responses_total{{class=\"{class}\"}} {}",
                counter.load(Ordering::Relaxed)
            );
        }

        let _ = writeln!(out, "# HELP {p}_uptime_seconds Process uptime in seconds.");
        let _ = writeln!(out, "# TYPE {p}_uptime_seconds gauge");
        let _ = writeln!(out, "{p}_uptime_seconds {uptime}");

        {
            let counters = self.custom_counters.read();
            for counter in counters.iter() {
                let _ = writeln!(
                    out,
                    "# HELP {} {}",
                    counter.name,
                    escape_help(&counter.help)
                );
                let _ = writeln!(out, "# TYPE {} counter", counter.name);
                let _ = writeln!(
                    out,
                    "{} {}",
                    counter.name,
                    counter.value.load(Ordering::Relaxed)
                );
            }
        }

        // Snapshot collectors before invoking them so callbacks cannot deadlock the registry lock.
        let collectors: Vec<GaugeCollector> = self.gauge_collectors.read().clone();
        if !collectors.is_empty() {
            let mut samples = Vec::new();
            for collector in collectors {
                samples.extend(collector());
            }
            render_gauge_samples(&mut out, &samples);
        }

        out
    }
}

/// A running loopback-only HTTP `/metrics` listener on a dedicated background thread.
///
/// Dropping the handle detaches the background listener thread so process-lifetime servers continue
/// serving; call [`LoopbackMetricsServer::shutdown`] to stop the listener and release its port.
pub struct LoopbackMetricsServer {
    local_addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for LoopbackMetricsServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopbackMetricsServer")
            .field("local_addr", &self.local_addr)
            .field("stopped", &self.shutdown.load(Ordering::Acquire))
            .finish()
    }
}

impl LoopbackMetricsServer {
    /// Validate `bind` as loopback-only, bind the TCP socket synchronously, and spawn the
    /// background `/metrics` listener serving `registry`.
    ///
    /// # Errors
    /// Returns [`MetricsBindError::Invalid`], [`MetricsBindError::NotLoopback`], or
    /// [`MetricsBindError::Io`] before any background thread is spawned.
    pub fn spawn(bind: &str, registry: Arc<HttpMetricsRegistry>) -> Result<Self, MetricsBindError> {
        Self::spawn_with_renderer(bind, Arc::new(move || registry.render()))
    }

    /// Validate `bind` as loopback-only, bind the TCP socket synchronously, and spawn the
    /// background `/metrics` listener backed by an arbitrary Prometheus text renderer.
    ///
    /// # Errors
    /// Returns [`MetricsBindError::Invalid`], [`MetricsBindError::NotLoopback`], or
    /// [`MetricsBindError::Io`] before any background thread is spawned.
    pub fn spawn_with_renderer(
        bind: &str,
        renderer: Arc<dyn Fn() -> String + Send + Sync>,
    ) -> Result<Self, MetricsBindError> {
        let address = validate_loopback_bind(bind)?;
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(false)?;
        let local_addr = listener.local_addr()?;
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = Arc::clone(&shutdown);
        let handle = std::thread::Builder::new()
            .name("pg-metrics".to_owned())
            .spawn(move || serve_loop(listener, renderer, thread_shutdown))?;
        Ok(Self {
            local_addr,
            shutdown,
            handle: Some(handle),
        })
    }

    /// The bound loopback socket address (useful when binding port `0` in tests).
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Signal the listener thread to exit and wait for it to finish.
    pub fn shutdown(mut self) {
        self.shutdown.store(true, Ordering::Release);
        // Wake blocking `accept()` on the bound loopback address.
        let _ = TcpStream::connect_timeout(&self.local_addr, Duration::from_millis(200));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_loop(
    listener: TcpListener,
    renderer: Arc<dyn Fn() -> String + Send + Sync>,
    shutdown: Arc<AtomicBool>,
) {
    loop {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                handle_connection(stream, renderer.as_ref());
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
            }
            Err(_) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

enum ScrapeRequest {
    GetMetrics,
    HeadMetrics,
    MethodNotAllowed,
    NotFound,
    Malformed,
}

fn handle_connection(mut stream: TcpStream, renderer: &(dyn Fn() -> String + Send + Sync)) {
    let _ = stream.set_read_timeout(Some(SCRAPE_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SCRAPE_IO_TIMEOUT));
    match read_request(&mut stream) {
        ScrapeRequest::GetMetrics => match render_scrape(renderer) {
            Ok(body) => {
                let header = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: {PROMETHEUS_CONTENT_TYPE}\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            }
            Err(()) => write_render_failure(&mut stream),
        },
        ScrapeRequest::HeadMetrics => match render_scrape(renderer) {
            Ok(body) => {
                let header = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: {PROMETHEUS_CONTENT_TYPE}\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
            }
            Err(()) => write_render_failure(&mut stream),
        },
        ScrapeRequest::MethodNotAllowed => {
            let body = "method not allowed\n";
            let response = format!(
                "HTTP/1.1 405 Method Not Allowed\r\nallow: GET, HEAD\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
        ScrapeRequest::NotFound => {
            let body = "not found\n";
            let response = format!(
                "HTTP/1.1 404 Not Found\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
        ScrapeRequest::Malformed => {
            let body = "bad request\n";
            let response = format!(
                "HTTP/1.1 400 Bad Request\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    }
    let _ = stream.flush();
}

/// Render one scrape, isolating a custom collector that panics.
///
/// A panicking gauge callback must not kill the listener thread (that would silently stop every
/// later scrape). The panic payload is never logged: it could quote a secret.
// The closure is the guaranteed-callable form here; clippy would otherwise push the equivalent
// `AssertUnwindSafe(renderer)` rewrite that relies on callable forwarding.
#[allow(clippy::redundant_closure)]
fn render_scrape(renderer: &(dyn Fn() -> String + Send + Sync)) -> Result<String, ()> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| renderer())).map_err(|_| ())
}

/// Answer `500` when the renderer panicked; the listener keeps serving the next scrape.
fn write_render_failure(stream: &mut TcpStream) {
    tracing::error!("metrics renderer panicked; the scrape answered 500");
    let body = "metrics renderer failed\n";
    let response = format!(
        "HTTP/1.1 500 Internal Server Error\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

fn read_request(stream: &mut TcpStream) -> ScrapeRequest {
    let mut buffer = [0_u8; MAX_REQUEST_BYTES];
    let mut used = 0;
    loop {
        if used == buffer.len() {
            return ScrapeRequest::Malformed;
        }
        match stream.read(&mut buffer[used..]) {
            Ok(0) => return ScrapeRequest::Malformed,
            Ok(read) => {
                used += read;
                if buffer[..used]
                    .windows(4)
                    .any(|window| window == b"\r\n\r\n")
                {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return ScrapeRequest::Malformed,
        }
    }
    let first_line_end = buffer[..used]
        .windows(2)
        .position(|window| window == b"\r\n")
        .unwrap_or(used);
    let Ok(line) = std::str::from_utf8(&buffer[..first_line_end]) else {
        return ScrapeRequest::Malformed;
    };
    let mut parts = line.split_ascii_whitespace();
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return ScrapeRequest::Malformed;
    };
    if !version.starts_with("HTTP/1.") {
        return ScrapeRequest::Malformed;
    }
    let path = target.split('?').next().unwrap_or(target);
    if path != "/metrics" {
        return ScrapeRequest::NotFound;
    }
    match method {
        "GET" => ScrapeRequest::GetMetrics,
        "HEAD" => ScrapeRequest::HeadMetrics,
        _ => ScrapeRequest::MethodNotAllowed,
    }
}

fn render_gauge_samples(out: &mut String, samples: &[GaugeSample]) {
    // Group samples by metric name while preserving first-seen order so `# HELP` and `# TYPE`
    // headers are emitted once per metric family (required by Prometheus text format 0.0.4).
    let mut index_by_name: HashMap<&str, usize> = HashMap::new();
    let mut groups: Vec<(&str, &str, Vec<&GaugeSample>)> = Vec::new();
    for sample in samples {
        if let Some(&idx) = index_by_name.get(sample.name.as_str()) {
            groups[idx].2.push(sample);
        } else {
            let idx = groups.len();
            index_by_name.insert(sample.name.as_str(), idx);
            groups.push((sample.name.as_str(), sample.help.as_str(), vec![sample]));
        }
    }

    for (name, help, family) in groups {
        let _ = writeln!(out, "# HELP {name} {}", escape_help(help));
        let _ = writeln!(out, "# TYPE {name} gauge");
        for sample in family {
            if sample.labels.is_empty() {
                let _ = writeln!(out, "{name} {}", sample.value.render());
            } else {
                let _ = write!(out, "{name}{{");
                for (i, (key, value)) in sample.labels.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    let _ = write!(out, "{key}=\"{}\"", escape_label_value(value));
                }
                let _ = writeln!(out, "}} {}", sample.value.render());
            }
        }
    }
}

fn sanitize_metric_prefix(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cleaned.push(ch);
        } else {
            cleaned.push('_');
        }
    }
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        return "pg_service".to_owned();
    }
    if trimmed.as_bytes()[0].is_ascii_digit() {
        format!("m_{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

fn escape_help(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n")
}

fn escape_label_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn format_prometheus_f64(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value.is_infinite() {
        if value.is_sign_positive() {
            "+Inf".to_owned()
        } else {
            "-Inf".to_owned()
        }
    } else if value == 0.0 {
        "0".to_owned()
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Shutdown;

    fn send_raw_http(addr: SocketAddr, request: &[u8]) -> String {
        let mut stream = TcpStream::connect(addr).expect("connect to loopback metrics");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set timeout");
        let _ = stream.write_all(request);
        let _ = stream.shutdown(Shutdown::Write);
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        response
    }

    #[test]
    fn validate_loopback_bind_accepts_ipv4_and_ipv6_loopback() {
        for bind in [
            "127.0.0.1:9100",
            " 127.0.0.1:9100 ",
            "127.0.0.1:0",
            "127.1.2.3:9600",
            "[::1]:9100",
        ] {
            let parsed = validate_loopback_bind(bind).expect(bind);
            assert!(parsed.ip().is_loopback(), "{bind}");
        }
    }

    #[test]
    fn validate_loopback_bind_refuses_non_loopback_and_hostnames() {
        for bind in [
            "0.0.0.0:9100",
            "[::]:9100",
            "10.0.0.11:9100",
            "192.168.1.5:9100",
        ] {
            let err = validate_loopback_bind(bind).expect_err(bind);
            assert!(
                matches!(err, MetricsBindError::NotLoopback(_)),
                "{bind}: {err}"
            );
            assert_eq!(
                err.to_string(),
                format!("METRICS_BIND_NOT_LOOPBACK: {bind} is not a loopback address")
            );
        }

        for bind in ["localhost:9100", "", "not-an-addr", "127.0.0.1"] {
            let err = validate_loopback_bind(bind).expect_err(bind);
            assert!(matches!(err, MetricsBindError::Invalid(_)), "{bind}: {err}");
            assert!(err.to_string().starts_with("METRICS_BIND_INVALID:"));
        }
    }

    #[test]
    fn parse_metrics_bind_trims_and_ignores_blank() {
        assert_eq!(parse_metrics_bind(None), None);
        assert_eq!(parse_metrics_bind(Some("")), None);
        assert_eq!(parse_metrics_bind(Some("   \t  ")), None);
        assert_eq!(
            parse_metrics_bind(Some(" 127.0.0.1:9600 ")),
            Some("127.0.0.1:9600".to_owned())
        );
    }

    #[test]
    fn registry_renders_prometheus_0_0_4_counters_histogram_and_gauges() {
        let registry =
            HttpMetricsRegistry::with_duration_buckets("pg_test_edge", vec![5.0, 25.0, 100.0]);
        registry.observe(200, 2.25);
        registry.observe(302, 12.5);
        registry.observe(404, 50.0);
        registry.observe(503, 250.0);

        let custom_counter = registry.register_counter(
            "pg_test_edge_upstream_retries_total",
            "Total upstream retries.",
        );
        custom_counter.fetch_add(7, Ordering::Relaxed);

        registry.register_gauge("pg_test_edge_active_streams", "Active streams.", || {
            MetricValue::Uint(3)
        });
        registry.register_gauge_collector(|| {
            vec![
                GaugeSample::int("pg_test_edge_pool_state", "Pool state\nline2", 1)
                    .with_label("node", "core-\"1\""),
                GaugeSample::int("pg_test_edge_pool_state", "Pool state\nline2", 0)
                    .with_label("node", "core-2"),
            ]
        });

        let text = registry.render();
        assert!(text.contains(
            "# TYPE pg_test_edge_http_requests_total counter\npg_test_edge_http_requests_total 4\n"
        ));
        assert!(text.contains("# TYPE pg_test_edge_http_request_duration_ms histogram\n"));
        assert!(text.contains("pg_test_edge_http_request_duration_ms_bucket{le=\"5\"} 1\n"));
        assert!(text.contains("pg_test_edge_http_request_duration_ms_bucket{le=\"25\"} 2\n"));
        assert!(text.contains("pg_test_edge_http_request_duration_ms_bucket{le=\"100\"} 3\n"));
        assert!(text.contains("pg_test_edge_http_request_duration_ms_bucket{le=\"+Inf\"} 4\n"));
        assert!(text.contains("pg_test_edge_http_request_duration_ms_sum 314.75\n"));
        assert!(text.contains("pg_test_edge_http_request_duration_ms_count 4\n"));
        assert!(text.contains("pg_test_edge_http_responses_total{class=\"2xx\"} 1\n"));
        assert!(text.contains("pg_test_edge_http_responses_total{class=\"3xx\"} 1\n"));
        assert!(text.contains("pg_test_edge_http_responses_total{class=\"4xx\"} 1\n"));
        assert!(text.contains("pg_test_edge_http_responses_total{class=\"5xx\"} 1\n"));
        assert!(
            text.contains("# TYPE pg_test_edge_uptime_seconds gauge\npg_test_edge_uptime_seconds ")
        );
        assert!(text.contains("# TYPE pg_test_edge_upstream_retries_total counter\npg_test_edge_upstream_retries_total 7\n"));
        assert!(text
            .contains("# TYPE pg_test_edge_active_streams gauge\npg_test_edge_active_streams 3\n"));
        // Grouped gauge family emits `# HELP` / `# TYPE` exactly once and escapes newlines/quotes.
        assert_eq!(
            text.matches("# TYPE pg_test_edge_pool_state gauge").count(),
            1
        );
        assert!(text.contains("# HELP pg_test_edge_pool_state Pool state\\nline2\n"));
        assert!(text.contains("pg_test_edge_pool_state{node=\"core-\\\"1\\\"\"} 1\n"));
        assert!(text.contains("pg_test_edge_pool_state{node=\"core-2\"} 0\n"));
    }

    #[test]
    fn histogram_clamps_negative_and_non_finite_durations() {
        let registry = HttpMetricsRegistry::with_duration_buckets("pg_edge", vec![10.0]);
        registry.observe(200, -5.0);
        registry.observe(200, f64::NAN);
        registry.observe(200, f64::INFINITY);
        let text = registry.render();
        assert!(text.contains("pg_edge_http_request_duration_ms_bucket{le=\"10\"} 3\n"));
        assert!(text.contains("pg_edge_http_request_duration_ms_bucket{le=\"+Inf\"} 3\n"));
        assert!(text.contains("pg_edge_http_request_duration_ms_sum 0\n"));
        assert!(text.contains("pg_edge_http_request_duration_ms_count 3\n"));
    }

    #[test]
    fn metric_value_formats_special_floats_per_prometheus_spec() {
        assert_eq!(MetricValue::Float(f64::NAN).render(), "NaN");
        assert_eq!(MetricValue::Float(f64::INFINITY).render(), "+Inf");
        assert_eq!(MetricValue::Float(f64::NEG_INFINITY).render(), "-Inf");
        assert_eq!(MetricValue::Float(-0.0).render(), "0");
        assert_eq!(MetricValue::Float(12.5).render(), "12.5");
        assert_eq!(MetricValue::Int(-4).render(), "-4");
        assert_eq!(MetricValue::Uint(42).render(), "42");
    }

    #[test]
    fn prefix_sanitization_produces_valid_identifiers() {
        assert_eq!(sanitize_metric_prefix("pg_core"), "pg_core");
        assert_eq!(sanitize_metric_prefix("pg-admin-edge_"), "pg_admin_edge");
        assert_eq!(sanitize_metric_prefix("123svc"), "m_123svc");
        assert_eq!(sanitize_metric_prefix("   "), "pg_service");
    }

    #[test]
    fn loopback_server_refuses_public_bind_before_opening_socket() {
        let registry = Arc::new(HttpMetricsRegistry::new("pg_test"));
        let err = LoopbackMetricsServer::spawn("0.0.0.0:19199", registry)
            .expect_err("public bind must fail");
        assert!(matches!(err, MetricsBindError::NotLoopback(_)));
        assert!(err.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));
    }

    #[test]
    fn loopback_server_serves_metrics_and_rejects_other_paths_and_methods() {
        let registry = Arc::new(HttpMetricsRegistry::new("pg_loopback_test"));
        registry.observe(201, 4.5);
        let server =
            LoopbackMetricsServer::spawn("127.0.0.1:0", Arc::clone(&registry)).expect("spawn");
        let addr = server.local_addr();
        assert!(addr.ip().is_loopback());

        let ok = send_raw_http(
            addr,
            b"GET /metrics?format=text HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n",
        );
        assert!(ok.starts_with("HTTP/1.1 200 OK\r\n"), "{ok}");
        assert!(ok.contains(PROMETHEUS_CONTENT_TYPE), "{ok}");
        assert!(
            ok.contains("pg_loopback_test_http_requests_total 1\n"),
            "{ok}"
        );
        assert!(
            ok.contains("pg_loopback_test_http_responses_total{class=\"2xx\"} 1\n"),
            "{ok}"
        );

        let head = send_raw_http(addr, b"HEAD /metrics HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
        assert!(
            head.ends_with("\r\n\r\n"),
            "HEAD must return no body: {head}"
        );

        let not_found = send_raw_http(addr, b"GET /health HTTP/1.1\r\n\r\n");
        assert!(
            not_found.starts_with("HTTP/1.1 404 Not Found\r\n"),
            "{not_found}"
        );

        let bad_method = send_raw_http(addr, b"POST /metrics HTTP/1.1\r\n\r\n");
        assert!(
            bad_method.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"),
            "{bad_method}"
        );

        let malformed = send_raw_http(addr, b"GARBAGE\r\n\r\n");
        assert!(
            malformed.starts_with("HTTP/1.1 400 Bad Request\r\n"),
            "{malformed}"
        );

        let oversized = vec![b'X'; MAX_REQUEST_BYTES + 16];
        let bad_size = send_raw_http(addr, &oversized);
        assert!(
            bad_size.starts_with("HTTP/1.1 400 Bad Request\r\n"),
            "{bad_size}"
        );

        server.shutdown();
    }

    #[test]
    fn a_panicking_renderer_answers_500_and_the_listener_keeps_serving() {
        let renders = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&renders);
        let renderer: Arc<dyn Fn() -> String + Send + Sync> = Arc::new(move || {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("collector failed");
            }
            "pg_after_panic 1\n".to_owned()
        });
        let server =
            LoopbackMetricsServer::spawn_with_renderer("127.0.0.1:0", renderer).expect("spawn");
        let addr = server.local_addr();

        let failed = send_raw_http(addr, b"GET /metrics HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        assert!(
            failed.starts_with("HTTP/1.1 500 Internal Server Error\r\n"),
            "{failed}"
        );

        // The listener thread survived the panic and answers the next scrape.
        let recovered = send_raw_http(addr, b"GET /metrics HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n");
        assert!(recovered.starts_with("HTTP/1.1 200 OK\r\n"), "{recovered}");
        assert!(recovered.contains("pg_after_panic 1\n"), "{recovered}");
        assert_eq!(renders.load(Ordering::SeqCst), 2);

        server.shutdown();
    }
}
