//! Request logger and the bounded access-log sink.
//!
//! Port of `core-back/lib/requestLogger/index.ts`:
//!
//! - terminal line `<ISO> #<6chars> <METHOD padded to 6><path> <status> <duration> [<len>b] [← ip]`;
//! - ANSI colour only on a TTY, 5xx to stderr, 4xx to stderr as warning-equivalent (TS uses
//!   `console.warn`, which is stderr);
//! - the access-log record `{request_id, channel, method, route_pattern, status_code, duration_ms,
//!   db_queries, db_duration_ms, actor_id, client_ip, created_at}` batched into the log database
//!   (`http_access_logs`) with a bounded buffer (`STORAGE_LOG_BUFFER_MAX`, flush 250 ms).
//!
//! The logger never fails a request: a closed sink or a database error only drops rows.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::io::{BufWriter, IsTerminal, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use tokio::sync::mpsc;
use tracing::warn;

/// Maximum characters of a logged path (the TS formatter does not cap; this is a safety bound).
const MAX_LOGGED_PATH: usize = 2_048;

/// One access-log row for `http_access_logs`.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessLogRecord {
    pub request_id: String,
    pub channel: &'static str,
    pub method: String,
    pub route_pattern: String,
    pub status_code: i32,
    pub duration_ms: f64,
    /// `dbQueries` (S-OPS-01): SQL statements executed while serving the request, when counted.
    pub db_queries: i32,
    /// `dbDurationMs` (S-OPS-01): time spent in SQL, when measured.
    pub db_duration_ms: i32,
    /// `actorId` (S-OPS-01): the authenticated user id, never a merchant or token id.
    pub actor_id: Option<uuid::Uuid>,
    pub client_ip: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `accessLogChannel`: which edge channel a core route belongs to.
#[must_use]
pub fn access_log_channel(path: &str) -> &'static str {
    if path.starts_with("/internal/admin") {
        "admin"
    } else if path.starts_with("/internal/merchant") {
        "merchant"
    } else if path.starts_with("/internal/checkout") {
        "checkout"
    } else {
        "webhook"
    }
}

/// `shortId`: `Math.random().toString(36).slice(2, 8)`.
#[must_use]
pub fn short_id() -> String {
    // 6 base36 characters from 32 random bits (the TS value is a float tail, so any 6 base36
    // characters are structurally identical).
    let bytes = pg_domain_auth::api_token::random_bytes();
    let value = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as u64;
    let mut text = String::new();
    let mut remaining = value;
    while text.len() < 6 {
        let digit = (remaining % 36) as u8;
        text.push(if digit < 10 {
            (b'0' + digit) as char
        } else {
            (b'a' + digit - 10) as char
        });
        remaining /= 36;
    }
    text
}

/// `formatDuration`: `123.4ms` below one second, `1.23s` above.
#[must_use]
pub fn format_duration(ms: f64) -> String {
    if ms < 1_000.0 {
        format!("{ms:.1}ms")
    } else {
        format!("{:.2}s", ms / 1_000.0)
    }
}

#[cfg(test)]
struct Palette {
    enabled: bool,
}

#[cfg(test)]
impl Palette {
    fn new(enabled: bool) -> Self {
        Self { enabled }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
}

fn method_colour(method: &str) -> &'static str {
    match method {
        "GET" => "32",
        "POST" => "33",
        "PUT" | "PATCH" => "34",
        "DELETE" => "31",
        _ => "37",
    }
}

fn status_colour(status: u16) -> &'static str {
    match status {
        500.. => "31",
        400..=499 => "33",
        300..=399 => "36",
        200..=299 => "32",
        _ => "37",
    }
}

/// One terminal request line.
#[derive(Debug, Clone, Copy)]
pub struct RequestLine<'a> {
    pub started_at: DateTime<Utc>,
    pub short: &'a str,
    pub method: &'a str,
    pub path: &'a str,
    pub status: u16,
    pub duration_ms: f64,
    pub content_length: Option<u64>,
    pub client_ip: Option<&'a str>,
    pub colour: bool,
}

static STDOUT_IS_TERMINAL: OnceLock<bool> = OnceLock::new();
static REQUEST_LOG_STDOUT_ENABLED: OnceLock<bool> = OnceLock::new();
static REQUEST_LOG_SENDER: OnceLock<Option<std::sync::mpsc::SyncSender<(u16, String)>>> =
    OnceLock::new();

const REQUEST_LOG_QUEUE_CAPACITY: usize = 4_096;

/// Cached `std::io::stdout().is_terminal()`.
#[must_use]
pub fn stdout_is_terminal() -> bool {
    *STDOUT_IS_TERMINAL.get_or_init(|| std::io::stdout().is_terminal())
}

/// Cached `REQUEST_LOG_STDOUT` toggle (defaults to `true`; `false` or `0` disables stdout/stderr
/// request-line emission).
#[must_use]
pub fn request_log_stdout_enabled() -> bool {
    *REQUEST_LOG_STDOUT_ENABLED.get_or_init(|| {
        std::env::var("REQUEST_LOG_STDOUT")
            .map(|value| {
                let trimmed = value.trim();
                !trimmed.eq_ignore_ascii_case("false") && trimmed != "0"
            })
            .unwrap_or(true)
    })
}

fn request_log_sender() -> Option<&'static std::sync::mpsc::SyncSender<(u16, String)>> {
    REQUEST_LOG_SENDER
        .get_or_init(|| {
            let (sender, receiver) =
                std::sync::mpsc::sync_channel::<(u16, String)>(REQUEST_LOG_QUEUE_CAPACITY);
            let spawned = std::thread::Builder::new()
                .name("pg-request-log".to_owned())
                .spawn(move || {
                    while let Ok(first) = receiver.recv() {
                        let mut batch = vec![first];
                        while let Ok(item) = receiver.try_recv() {
                            batch.push(item);
                            if batch.len() >= 128 {
                                break;
                            }
                        }
                        let mut has_ok = false;
                        let mut has_err = false;
                        for (status, _) in &batch {
                            if *status >= 400 {
                                has_err = true;
                            } else {
                                has_ok = true;
                            }
                        }
                        if has_ok {
                            let mut stdout = BufWriter::new(std::io::stdout().lock());
                            for (status, line) in &batch {
                                if *status < 400 {
                                    let _ = writeln!(stdout, "{line}");
                                }
                            }
                            let _ = stdout.flush();
                        }
                        if has_err {
                            let mut stderr = BufWriter::new(std::io::stderr().lock());
                            for (status, line) in &batch {
                                if *status >= 400 {
                                    let _ = writeln!(stderr, "{line}");
                                }
                            }
                            let _ = stderr.flush();
                        }
                    }
                });
            spawned.ok().map(|_| sender)
        })
        .as_ref()
}

fn write_painted(
    output: &mut String,
    colour: bool,
    code: &str,
    write_inner: impl FnOnce(&mut String),
) {
    if colour {
        let _ = write!(output, "\x1b[{code}m");
        write_inner(output);
        output.push_str("\x1b[0m");
    } else {
        write_inner(output);
    }
}

fn write_duration(output: &mut String, ms: f64) {
    if ms < 1_000.0 {
        let _ = write!(output, "{ms:.1}ms");
    } else {
        let _ = write!(output, "{:.2}s", ms / 1_000.0);
    }
}

/// Format the terminal line exactly like the TS logger (ANSI only when `colour` is enabled).
#[must_use]
pub fn format_request_line(line: &RequestLine<'_>) -> String {
    let mut output = String::with_capacity(160);
    write_painted(&mut output, line.colour, "2", |out| {
        let _ = write!(
            out,
            "{} #{}",
            line.started_at.format("%Y-%m-%dT%H:%M:%S%.3fZ"),
            line.short
        );
    });
    output.push(' ');
    write_painted(
        &mut output,
        line.colour,
        method_colour(line.method),
        |out| {
            let _ = write!(out, "{:<6}", line.method);
        },
    );
    // `${method.padEnd(6)}${requestPath}` — no separator after the padded method.
    output.push_str(line.path);
    output.push(' ');
    write_painted(
        &mut output,
        line.colour,
        status_colour(line.status),
        |out| {
            let _ = write!(out, "{}", line.status);
        },
    );
    output.push(' ');
    write_painted(&mut output, line.colour, "2", |out| {
        write_duration(out, line.duration_ms);
    });
    if let Some(length) = line.content_length {
        output.push(' ');
        write_painted(&mut output, line.colour, "2", |out| {
            let _ = write!(out, "{length}b");
        });
    }
    if let Some(ip) = line.client_ip {
        output.push(' ');
        write_painted(&mut output, line.colour, "2", |out| {
            let _ = write!(out, "← {ip}");
        });
    }
    output
}

/// Write one request line to stdout/stderr, matching the TS channel choice.
pub fn emit_request_line(status: u16, line: &str) {
    if !request_log_stdout_enabled() {
        return;
    }
    let colour = stdout_is_terminal();
    let owned_line = if !colour && line.as_bytes().contains(&b'\x1b') {
        strip_ansi(line)
    } else {
        line.to_owned()
    };
    if let Some(sender) = request_log_sender() {
        // Best-effort non-blocking queue: drop if full so hot async workers never contend.
        let _ = sender.try_send((status, owned_line));
        return;
    }
    if status >= 400 {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "{owned_line}");
    } else {
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "{owned_line}");
    }
}

fn strip_ansi(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character == '\x1b' {
            for next in chars.by_ref() {
                if next == 'm' {
                    break;
                }
            }
        } else {
            output.push(character);
        }
    }
    output
}

/// Bounded access-log sink writing to the log database.
#[derive(Debug)]
pub struct AccessLogSink {
    sender: mpsc::Sender<AccessLogRecord>,
    dropped: AtomicU64,
}

impl AccessLogSink {
    /// Spawn the flush task for a log pool. Returns `None` when no log database is configured.
    #[must_use]
    pub fn spawn(pool: sqlx::PgPool, buffer_max: usize, flush_interval_ms: u64) -> Arc<Self> {
        let capacity = buffer_max.max(1);
        let (sender, mut receiver) = mpsc::channel::<AccessLogRecord>(capacity);
        let sink = Arc::new(Self {
            sender,
            dropped: AtomicU64::new(0),
        });
        tokio::spawn(async move {
            let mut batch: Vec<AccessLogRecord> = Vec::with_capacity(capacity);
            let mut ticker =
                tokio::time::interval(Duration::from_millis(flush_interval_ms.max(10)));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        if !batch.is_empty() {
                            flush(&pool, &mut batch).await;
                        }
                    }
                    record = receiver.recv() => {
                        match record {
                            Some(record) => {
                                batch.push(record);
                                if batch.len() >= capacity {
                                    flush(&pool, &mut batch).await;
                                }
                            }
                            None => {
                                if !batch.is_empty() {
                                    flush(&pool, &mut batch).await;
                                }
                                break;
                            }
                        }
                    }
                }
            }
        });
        sink
    }

    /// Queue one record. A full buffer drops the row (the TS sink does the same at its bound).
    pub fn write(&self, record: AccessLogRecord) {
        if self.sender.try_send(record).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Rows dropped because the buffer was full.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

async fn flush(pool: &sqlx::PgPool, batch: &mut Vec<AccessLogRecord>) {
    if batch.is_empty() {
        return;
    }
    let rows = std::mem::take(batch);
    let mut builder: sqlx::QueryBuilder<sqlx::Postgres> = sqlx::QueryBuilder::new(
        "INSERT INTO http_access_logs (request_id, channel, method, route_pattern, status_code, duration_ms, db_queries, db_duration_ms, actor_id, client_ip, created_at) ",
    );
    builder.push_values(&rows, |mut bind, row| {
        bind.push_bind(row.request_id.as_str())
            .push_bind(row.channel)
            .push_bind(row.method.as_str())
            .push_bind(&row.route_pattern)
            .push_bind(i16::try_from(row.status_code).unwrap_or(0))
            .push_bind(i32::try_from(row.duration_ms.round() as i64).unwrap_or(i32::MAX))
            .push_bind(i16::try_from(row.db_queries).unwrap_or(0))
            .push_bind(row.db_duration_ms)
            .push_bind(row.actor_id)
            .push_bind(row.client_ip.as_deref())
            .push_bind(row.created_at);
    });
    if let Err(error) = builder.build().execute(pool).await {
        warn!(error = %error, rows = rows.len(), "access-log flush failed");
    }
}

/// Clamp a path before logging (a hostile request line must not flood the log).
#[must_use]
pub fn logged_path(path: &str) -> &str {
    if path.len() <= MAX_LOGGED_PATH {
        path
    } else {
        let mut end = MAX_LOGGED_PATH;
        while !path.is_char_boundary(end) {
            end -= 1;
        }
        &path[..end]
    }
}

/// Wall-clock start instant used by the logger.
#[derive(Debug, Clone, Copy)]
pub struct Started {
    pub at: DateTime<Utc>,
    pub instant: Instant,
}

impl Started {
    #[must_use]
    pub fn now() -> Self {
        Self {
            at: Utc::now(),
            instant: Instant::now(),
        }
    }

    #[must_use]
    pub fn elapsed_ms(&self) -> f64 {
        self.instant.elapsed().as_secs_f64() * 1_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_id_is_six_base36_characters() {
        for _ in 0..20 {
            let id = short_id();
            assert_eq!(id.len(), 6);
            assert!(id
                .chars()
                .all(|character| character.is_ascii_digit() || character.is_ascii_lowercase()));
        }
    }

    #[test]
    fn durations_match_the_ts_format() {
        assert_eq!(format_duration(12.34), "12.3ms");
        assert_eq!(format_duration(999.99), "1000.0ms");
        assert_eq!(format_duration(1_234.0), "1.23s");
    }

    #[test]
    fn logged_path_truncates_on_utf8_char_boundary() {
        let mut path = "a".repeat(MAX_LOGGED_PATH - 1);
        path.push('é'); // 2 bytes straddling MAX_LOGGED_PATH
        let clamped = logged_path(&path);
        assert_eq!(clamped.len(), MAX_LOGGED_PATH - 1);
        assert!(clamped.is_ascii());
    }

    #[test]
    fn channel_is_derived_from_the_path() {
        assert_eq!(access_log_channel("/internal/admin/merchants"), "admin");
        assert_eq!(access_log_channel("/internal/merchant/wallets"), "merchant");
        assert_eq!(access_log_channel("/internal/checkout/pay"), "checkout");
        assert_eq!(access_log_channel("/api/public/links"), "webhook");
    }

    #[test]
    fn request_line_has_the_documented_shape() {
        let started = DateTime::parse_from_rfc3339("2026-11-28T10:00:00Z")
            .expect("date")
            .with_timezone(&Utc);
        let line = format_request_line(&RequestLine {
            started_at: started,
            short: "abc123",
            method: "GET",
            path: "/internal/admin/health",
            status: 200,
            duration_ms: 12.34,
            content_length: Some(42),
            client_ip: Some("127.0.0.1"),
            colour: false,
        });
        assert_eq!(
            line,
            "2026-11-28T10:00:00.000Z #abc123 GET   /internal/admin/health 200 12.3ms 42b ← 127.0.0.1"
        );
    }

    #[test]
    fn ansi_is_stripped_and_reapplied() {
        let painted = Palette::new(true).paint("32", "GET");
        assert_eq!(strip_ansi(&painted), "GET");

        let started = DateTime::parse_from_rfc3339("2026-11-28T10:00:00Z")
            .expect("date")
            .with_timezone(&Utc);
        let colored = format_request_line(&RequestLine {
            started_at: started,
            short: "abc123",
            method: "POST",
            path: "/internal/admin/health",
            status: 201,
            duration_ms: 12.34,
            content_length: Some(42),
            client_ip: Some("127.0.0.1"),
            colour: true,
        });
        assert!(colored.contains("\x1b["));
        assert_eq!(
            strip_ansi(&colored),
            "2026-11-28T10:00:00.000Z #abc123 POST  /internal/admin/health 201 12.3ms 42b ← 127.0.0.1"
        );
    }

    #[test]
    fn long_paths_are_clamped() {
        let path = "a".repeat(MAX_LOGGED_PATH + 10);
        assert_eq!(logged_path(&path).len(), MAX_LOGGED_PATH);
    }
}
