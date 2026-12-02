//! Execution transport for the stress harness.
//!
//! One trait carries every side effect a scenario needs: SSH command execution and uploads,
//! database load sessions, HTTP availability probes and (optional) payment traffic. Production uses
//! [`SshTransport`] over the D1 runner; tests use the scripted [`FakeTransport`], so checks,
//! outcome parsing, guards and reports are exercised without a machine.
//!
//! Database load uses `psql` long-lived sessions through PgBouncer (the shape that makes
//! `systemctl restart pgbouncer` hang under the stock SIGTERM) with the password in a private
//! `PGPASSFILE`, never argv or the environment. HTTP probes and payment requests are real network
//! traffic; HTTPS payment endpoints are driven through `curl` so no TLS client is added to the
//! deploy binary.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ssh::{CommandOutput, RemoteRunner, SshTarget};
use crate::util;

/// A database-load worker pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbLoadSpec {
    /// PostgreSQL (or PgBouncer) host.
    pub host: String,
    /// Pooler port (the client shape under test).
    pub port: u16,
    /// Login role.
    pub user: String,
    /// Password; written to a 0600 `PGPASSFILE`, never argv.
    pub password: String,
    /// Database.
    pub database: String,
    /// Long-lived sessions.
    pub workers: usize,
}

/// Live load counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoadSnapshot {
    /// Successful queries.
    pub queries: u64,
    /// Failed attempts (a dropped connection counts once per failure window).
    pub errors: u64,
}

/// What the load saw when it stopped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoadSummary {
    /// Configured workers.
    pub workers: usize,
    /// Successful queries.
    pub queries: u64,
    /// Failed attempts.
    pub errors: u64,
    /// Longest time any worker could not run a query.
    pub max_outage_ms: u64,
    /// Workers still failing when the load stopped.
    pub unrecovered: usize,
    /// Wall time.
    pub duration_ms: u64,
}

/// A running load. Dropping it without `stop` also stops the workers.
pub trait LoadHandle: Send {
    /// Live counters.
    fn snapshot(&mut self) -> LoadSnapshot;
    /// Stop and summarise.
    fn stop(self: Box<Self>) -> LoadSummary;
}

/// One HTTP endpoint's availability.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpProbeSummary {
    /// URL.
    pub url: String,
    /// Requests issued.
    pub requests: u64,
    /// Failed requests.
    pub failures: u64,
    /// Longest contiguous failure window.
    pub max_outage_ms: u64,
}

/// A running availability probe.
pub trait ProbeHandle: Send {
    /// Stop and summarise each URL.
    fn stop(self: Box<Self>) -> Vec<HttpProbeSummary>;
}

/// Payment traffic configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentLoadSpec {
    /// Loopback HTTP(S) endpoint that creates an attempt.
    pub url: String,
    /// Bearer token (optional).
    pub token: String,
    /// JSON body.
    pub body: String,
    /// Pause between requests.
    pub interval: Duration,
}

/// Live payment counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaymentSnapshot {
    /// Requests issued.
    pub requests: u64,
    /// Non-2xx or transport failures.
    pub failures: u64,
}

/// Payment load result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaymentLoadSummary {
    /// Requests issued.
    pub requests: u64,
    /// Non-2xx or transport failures.
    pub failures: u64,
    /// Longest contiguous failure window.
    pub max_outage_ms: u64,
}

/// A running payment load.
pub trait PaymentLoadHandle: Send {
    /// Live counters.
    fn snapshot(&mut self) -> PaymentSnapshot;
    /// Stop and summarise.
    fn stop(self: Box<Self>) -> PaymentLoadSummary;
}

/// Every side effect a scenario needs.
pub trait StressTransport {
    /// Run a bash script (`privileged` means through sudo).
    fn exec(
        &mut self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandOutput, String>;

    /// Upload bytes to an absolute remote path with a mode.
    fn upload(&mut self, remote: &str, mode: u32, data: &[u8]) -> Result<(), String>;

    /// Start database load.
    fn start_db_load(&mut self, spec: &DbLoadSpec) -> Result<Box<dyn LoadHandle>, String>;

    /// Probe URLs at an interval.
    fn start_http_probe(
        &mut self,
        urls: &[String],
        interval: Duration,
    ) -> Result<Box<dyn ProbeHandle>, String>;

    /// Start payment traffic.
    fn start_payment_load(
        &mut self,
        spec: &PaymentLoadSpec,
    ) -> Result<Box<dyn PaymentLoadHandle>, String>;

    /// Sleep. Tests override this to keep the suite fast.
    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

// ---------------------------------------------------------------------------
// Real SSH + network transport
// ---------------------------------------------------------------------------

/// The real transport: SSH for commands/uploads, in-process HTTP for availability, `psql` for
/// load and `curl` for payment traffic.
pub struct SshTransport {
    runner: RemoteRunner,
}

impl SshTransport {
    /// Build the target from a parsed `deploy.env`.
    pub fn target_from_env(env: &BTreeMap<String, String>) -> Result<SshTarget, String> {
        let value = |keys: &[&str]| -> Option<String> {
            keys.iter()
                .find_map(|key| env.get(*key))
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let address = value(&["PG_SSH_HOST", "STRESS_SSH_HOST", "CORE_SSH_HOST"])
            .unwrap_or_else(|| "127.0.0.1".to_owned());
        let user = value(&["PG_SSH_USER", "STRESS_SSH_USER", "CORE_SSH_USER"])
            .unwrap_or_else(|| "root".to_owned());
        let port = value(&["PG_SSH_PORT", "STRESS_SSH_PORT"])
            .map(|port| {
                port.parse::<u16>()
                    .map_err(|_| format!("PG_SSH_PORT '{port}' is not a port"))
            })
            .transpose()?
            .unwrap_or(22);
        let key_path = value(&["PG_SSH_KEY_PATH", "STRESS_SSH_KEY"]).map(std::path::PathBuf::from);
        Ok(SshTarget {
            name: format!("stress-{address}"),
            address,
            port,
            user,
            key_path,
            sudo_reference: None,
        })
    }

    /// Connect with pinned host keys (unpinned only when the caller explicitly allows it for a
    /// loopback address).
    pub fn connect(
        env: &BTreeMap<String, String>,
        known_hosts: &std::path::Path,
        sudo_password_env: &str,
        allow_unpinned: bool,
    ) -> Result<Self, String> {
        let target = Self::target_from_env(env)?;
        let known = crate::ssh::KnownHosts::load(known_hosts).map_err(|error| error.to_string())?;
        let sudo = std::env::var(sudo_password_env)
            .ok()
            .filter(|password| !password.is_empty())
            .or_else(|| env.get("PG_SUDO_PASSWORD").cloned())
            .or_else(|| env.get("CORE_SUDO_PASSWORD").cloned())
            .filter(|password| !password.is_empty());
        let runner =
            RemoteRunner::connect(&target, &known, sudo, allow_unpinned).map_err(|error| {
                format!(
                    "cannot connect to {}@{}:{}: {error}",
                    target.user, target.address, target.port
                )
            })?;
        Ok(Self { runner })
    }
}

impl StressTransport for SshTransport {
    fn exec(
        &mut self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandOutput, String> {
        let result = if privileged {
            self.runner.run_privileged(script, timeout)
        } else {
            self.runner.run_script(script, timeout)
        };
        result.map_err(|error| error.to_string())
    }

    fn upload(&mut self, remote: &str, mode: u32, data: &[u8]) -> Result<(), String> {
        self.runner
            .upload(remote, mode, data)
            .map_err(|error| error.to_string())
    }

    fn start_db_load(&mut self, spec: &DbLoadSpec) -> Result<Box<dyn LoadHandle>, String> {
        Ok(Box::new(ThreadedLoad::start(spec.clone())?))
    }

    fn start_http_probe(
        &mut self,
        urls: &[String],
        interval: Duration,
    ) -> Result<Box<dyn ProbeHandle>, String> {
        Ok(Box::new(ThreadedProbe::start(urls, interval)))
    }

    fn start_payment_load(
        &mut self,
        spec: &PaymentLoadSpec,
    ) -> Result<Box<dyn PaymentLoadHandle>, String> {
        Ok(Box::new(ThreadedPaymentLoad::start(spec.clone())))
    }
}

// ---------------------------------------------------------------------------
// HTTP/1.1 client (plain HTTP; HTTPS payment traffic uses curl)
// ---------------------------------------------------------------------------

/// A parsed plain-HTTP URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpUrl {
    /// Host without brackets.
    pub host: String,
    /// Port (80 when omitted).
    pub port: u16,
    /// Path and query, always starting with `/`.
    pub path: String,
}

/// Parse `http://host[:port][/path]`.
pub fn parse_http_url(raw: &str) -> Result<HttpUrl, String> {
    let rest = raw
        .strip_prefix("http://")
        .ok_or_else(|| format!("'{raw}' is not a plain http:// URL"))?;
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(format!("'{raw}' has no host"));
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, tail) = inner
            .split_once(']')
            .ok_or_else(|| format!("'{raw}' has an unclosed IPv6 address"))?;
        let port = match tail.strip_prefix(':') {
            Some(port) if !port.is_empty() => port
                .parse::<u16>()
                .map_err(|_| format!("'{raw}' has an invalid port"))?,
            Some(_) => return Err(format!("'{raw}' has an empty port")),
            None => 80,
        };
        (host.to_owned(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (
                host.to_owned(),
                port.parse::<u16>()
                    .map_err(|_| format!("'{raw}' has an invalid port"))?,
            ),
            _ => (authority.to_owned(), 80),
        }
    };
    if host.is_empty() {
        return Err(format!("'{raw}' has no host"));
    }
    Ok(HttpUrl {
        host,
        port,
        path: if path.is_empty() { "/" } else { path }.to_owned(),
    })
}

/// A minimal HTTP response: status plus the first bytes of the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Status code.
    pub status: u16,
    /// First bytes of the body (bounded).
    pub body: Vec<u8>,
}

/// Perform one HTTP/1.1 request over a plain connection.
pub fn http_request(
    method: &str,
    raw_url: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    let url = parse_http_url(raw_url)?;
    let address = if url.host.contains(':') {
        format!("[{}]:{}", url.host, url.port)
    } else {
        format!("{}:{}", url.host, url.port)
    };
    let socket = address
        .to_socket_addrs()
        .map_err(|error| format!("{address}: {error}"))?
        .next()
        .ok_or_else(|| format!("{address} did not resolve"))?;
    let mut stream = TcpStream::connect_timeout(&socket, timeout)
        .map_err(|error| format!("{socket}: {error}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let body = body.unwrap_or_default();
    let mut request = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n",
        url.path,
        url.host,
        body.len()
    );
    for (name, value) in headers {
        if name.contains('\r')
            || name.contains('\n')
            || value.contains('\r')
            || value.contains('\n')
        {
            return Err("header contains a newline".to_owned());
        }
        request.push_str(name);
        request.push_str(": ");
        request.push_str(value);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush())
        .map_err(|error| format!("{socket}: {error}"))?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|error| format!("{socket}: {error}"))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| format!("{socket}: invalid status line"))?;
    let mut response_body = Vec::new();
    let _ = reader.take(4096).read_to_end(&mut response_body);
    Ok(HttpResponse {
        status,
        body: response_body,
    })
}

/// GET a URL and return the status, or `None` on a connection error.
#[must_use]
pub fn http_get_status(raw_url: &str, timeout: Duration) -> Option<u16> {
    http_request("GET", raw_url, &[], None, timeout)
        .ok()
        .map(|response| response.status)
}

/// A 502/503/504 or a connection error means the backend behind the vhost is down.
#[must_use]
pub fn is_down(status: Option<u16>) -> bool {
    matches!(status, None | Some(502) | Some(503) | Some(504))
}

// ---------------------------------------------------------------------------
// Outage accounting (pure)
// ---------------------------------------------------------------------------

/// Contiguous failure windows in milliseconds: from the first failed sample to the next success.
#[must_use]
pub fn outage_windows(samples: &[(u64, bool)], ended_at: u64) -> Vec<u64> {
    let mut windows = Vec::new();
    let mut failing_since: Option<u64> = None;
    for (at, ok) in samples {
        if !ok && failing_since.is_none() {
            failing_since = Some(*at);
        }
        if *ok {
            if let Some(start) = failing_since.take() {
                windows.push(at.saturating_sub(start));
            }
        }
    }
    if let Some(start) = failing_since {
        windows.push(ended_at.saturating_sub(start));
    }
    windows
}

// ---------------------------------------------------------------------------
// Database load
// ---------------------------------------------------------------------------

#[derive(Default)]
struct SharedLoad {
    queries: AtomicU64,
    errors: AtomicU64,
    failing_now: AtomicUsize,
    outages: Mutex<Vec<u64>>,
    stop: AtomicBool,
}

struct ThreadedLoad {
    shared: Arc<SharedLoad>,
    workers: Vec<std::thread::JoinHandle<()>>,
    started: Instant,
    worker_count: usize,
    _pgpass: TempPgpass,
}

impl ThreadedLoad {
    fn start(spec: DbLoadSpec) -> Result<Self, String> {
        if spec.workers == 0 {
            return Err("database load needs at least one worker".to_owned());
        }
        let pgpass = TempPgpass::create(&spec)?;
        let shared = Arc::new(SharedLoad::default());
        let mut workers = Vec::with_capacity(spec.workers);
        for index in 0..spec.workers {
            let shared = Arc::clone(&shared);
            let spec = spec.clone();
            let pgpass_path = pgpass.path_string();
            workers.push(std::thread::spawn(move || {
                db_worker(spec, pgpass_path, shared, index as u64 + 1);
            }));
        }
        Ok(Self {
            shared,
            workers,
            started: Instant::now(),
            worker_count: spec.workers,
            _pgpass: pgpass,
        })
    }
}

impl LoadHandle for ThreadedLoad {
    fn snapshot(&mut self) -> LoadSnapshot {
        LoadSnapshot {
            queries: self.shared.queries.load(Ordering::Relaxed),
            errors: self.shared.errors.load(Ordering::Relaxed),
        }
    }

    fn stop(mut self: Box<Self>) -> LoadSummary {
        self.shared.stop.store(true, Ordering::SeqCst);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
        let outages = self
            .shared
            .outages
            .lock()
            .map(|values| values.clone())
            .unwrap_or_default();
        LoadSummary {
            workers: self.worker_count,
            queries: self.shared.queries.load(Ordering::Relaxed),
            errors: self.shared.errors.load(Ordering::Relaxed),
            max_outage_ms: outages.iter().copied().max().unwrap_or(0),
            unrecovered: self.shared.failing_now.load(Ordering::Relaxed),
            duration_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
        }
    }
}

impl Drop for ThreadedLoad {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn db_worker(spec: DbLoadSpec, pgpass_path: String, shared: Arc<SharedLoad>, seed: u64) {
    let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    let mut client: Option<PsqlClient> = None;
    let mut failing_since: Option<Instant> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        if client.is_none() {
            match spawn_psql(&spec, &pgpass_path) {
                Ok(spawned) => client = Some(spawned),
                Err(_) => {
                    record_failure(&shared, &mut failing_since);
                    sleep_interruptible(&shared, Duration::from_millis(200));
                    continue;
                }
            }
        }
        if let Some(current) = client.as_mut() {
            match current.query() {
                Ok(()) => {
                    shared.queries.fetch_add(1, Ordering::Relaxed);
                    record_success(&shared, &mut failing_since);
                }
                Err(_) => {
                    record_failure(&shared, &mut failing_since);
                    client = None;
                    sleep_interruptible(&shared, Duration::from_millis(200));
                    continue;
                }
            }
        }
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let delay = 50 + (state >> 33) % 200;
        sleep_interruptible(&shared, Duration::from_millis(delay));
    }
    drop(client);
}

fn record_failure(shared: &SharedLoad, failing_since: &mut Option<Instant>) {
    shared.errors.fetch_add(1, Ordering::Relaxed);
    if failing_since.is_none() {
        *failing_since = Some(Instant::now());
        shared.failing_now.fetch_add(1, Ordering::Relaxed);
    }
}

fn record_success(shared: &SharedLoad, failing_since: &mut Option<Instant>) {
    if let Some(started) = failing_since.take() {
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Ok(mut outages) = shared.outages.lock() {
            outages.push(elapsed);
        }
        shared.failing_now.fetch_sub(1, Ordering::Relaxed);
    }
}

fn sleep_interruptible(shared: &SharedLoad, duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline && !shared.stop.load(Ordering::SeqCst) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(20)));
    }
}

struct PsqlClient {
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<Option<String>>,
}

impl PsqlClient {
    fn query(&mut self) -> Result<(), String> {
        self.stdin
            .write_all(b"SELECT 1;\n")
            .and_then(|()| self.stdin.flush())
            .map_err(|error| format!("psql stdin: {error}"))?;
        match self.replies.recv_timeout(Duration::from_secs(5)) {
            Ok(Some(_line)) => Ok(()),
            Ok(None) => Err("psql closed the connection".to_owned()),
            Err(RecvTimeoutError::Timeout) => Err("psql query timed out".to_owned()),
            Err(RecvTimeoutError::Disconnected) => Err("psql reader stopped".to_owned()),
        }
    }
}

impl Drop for PsqlClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_psql(spec: &DbLoadSpec, pgpass_path: &str) -> Result<PsqlClient, String> {
    let port = spec.port.to_string();
    let host = spec.host.as_str();
    let user = spec.user.as_str();
    let database = spec.database.as_str();
    let mut child = Command::new("psql")
        .args([
            "-X",
            "-q",
            "-A",
            "-t",
            "-w",
            "-v",
            "ON_ERROR_STOP=0",
            "-h",
            host,
            "-p",
            port.as_str(),
            "-U",
            user,
            "-d",
            database,
        ])
        .env("PGPASSFILE", pgpass_path)
        .env("PGCONNECT_TIMEOUT", "3")
        .env("PGAPPNAME", "pgctl-stress")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start psql: {error}"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "psql has no stdin".to_owned())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "psql has no stdout".to_owned())?;
    let (sender, replies) = mpsc::channel();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if sender.send(Some(line)).is_err() {
                break;
            }
        }
        let _ = sender.send(None);
    });
    Ok(PsqlClient {
        child,
        stdin,
        replies,
    })
}

struct TempPgpass {
    directory: std::path::PathBuf,
    file: std::path::PathBuf,
}

impl TempPgpass {
    fn create(spec: &DbLoadSpec) -> Result<Self, String> {
        let directory = std::env::temp_dir().join(format!(
            "pgctl-stress-pgpass-{}-{}",
            std::process::id(),
            util::now_unix()
        ));
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("{}: {error}", directory.display()))?;
        }
        let file = directory.join("pgpass");
        let line = pgpass_line(
            &spec.host,
            spec.port,
            &spec.database,
            &spec.user,
            &spec.password,
        );
        util::write_atomic(&file, format!("{line}\n").as_bytes(), 0o600)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        Ok(Self { directory, file })
    }

    fn path_string(&self) -> String {
        self.file.display().to_string()
    }
}

impl Drop for TempPgpass {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// libpq `pgpass` line with `:` and `\` escaped.
#[must_use]
pub fn pgpass_line(host: &str, port: u16, database: &str, user: &str, password: &str) -> String {
    fn escape(value: &str) -> String {
        value.replace('\\', "\\\\").replace(':', "\\:")
    }
    format!(
        "{}:{}:{}:{}:{}",
        escape(host),
        port,
        escape(database),
        escape(user),
        escape(password)
    )
}

// ---------------------------------------------------------------------------
// Availability probe
// ---------------------------------------------------------------------------

type ProbeThreadResult = (u64, Vec<(u64, bool)>);

struct ThreadedProbe {
    stop: Arc<AtomicBool>,
    threads: Vec<(String, std::thread::JoinHandle<ProbeThreadResult>)>,
    started: Instant,
}

impl ThreadedProbe {
    fn start(urls: &[String], interval: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let interval = interval.max(Duration::from_millis(20));
        let mut threads = Vec::with_capacity(urls.len());
        for url in urls {
            let url = url.clone();
            let stop = Arc::clone(&stop);
            let start = started;
            threads.push((
                url.clone(),
                std::thread::spawn(move || {
                    let mut samples: Vec<(u64, bool)> = Vec::new();
                    let mut requests = 0u64;
                    while !stop.load(Ordering::Relaxed) {
                        let status = http_get_status(&url, Duration::from_millis(1500));
                        requests += 1;
                        samples.push((
                            u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
                            !is_down(status),
                        ));
                        std::thread::sleep(interval);
                    }
                    (requests, samples)
                }),
            ));
        }
        Self {
            stop,
            threads,
            started,
        }
    }
}

impl ProbeHandle for ThreadedProbe {
    fn stop(mut self: Box<Self>) -> Vec<HttpProbeSummary> {
        self.stop.store(true, Ordering::SeqCst);
        let ended = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut summaries = Vec::with_capacity(self.threads.len());
        for (url, thread) in self.threads.drain(..) {
            let (requests, samples) = thread.join().unwrap_or_default();
            summaries.push(HttpProbeSummary {
                url,
                requests,
                failures: samples.iter().filter(|(_, ok)| !ok).count() as u64,
                max_outage_ms: outage_windows(&samples, ended)
                    .into_iter()
                    .max()
                    .unwrap_or(0),
            });
        }
        summaries
    }
}

impl Drop for ThreadedProbe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for (_, thread) in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Payment traffic (curl for HTTPS support)
// ---------------------------------------------------------------------------

struct ThreadedPaymentLoad {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<ProbeThreadResult>>,
    started: Instant,
}

impl ThreadedPaymentLoad {
    fn start(spec: PaymentLoadSpec) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let interval = spec.interval.max(Duration::from_millis(20));
        let flag = Arc::clone(&stop);
        let start = started;
        let thread = std::thread::spawn(move || {
            let mut requests = 0u64;
            let mut samples = Vec::new();
            while !flag.load(Ordering::Relaxed) {
                let ok = curl_payment(&spec).unwrap_or(false);
                requests += 1;
                samples.push((
                    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
                    ok,
                ));
                std::thread::sleep(interval);
            }
            (requests, samples)
        });
        Self {
            stop,
            thread: Some(thread),
            started,
        }
    }
}

impl PaymentLoadHandle for ThreadedPaymentLoad {
    fn snapshot(&mut self) -> PaymentSnapshot {
        PaymentSnapshot::default()
    }

    fn stop(mut self: Box<Self>) -> PaymentLoadSummary {
        self.stop.store(true, Ordering::SeqCst);
        let (requests, samples) = self
            .thread
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        let ended = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        PaymentLoadSummary {
            requests,
            failures: samples.iter().filter(|(_, ok)| !ok).count() as u64,
            max_outage_ms: outage_windows(&samples, ended)
                .into_iter()
                .max()
                .unwrap_or(0),
        }
    }
}

impl Drop for ThreadedPaymentLoad {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn curl_payment(spec: &PaymentLoadSpec) -> Result<bool, String> {
    let mut config = String::from(
        "silent\nshow-error\noutput = \"/dev/null\"\nwrite-out = \"%{http_code}\"\nmax-time = 5\n",
    );
    config.push_str(&format!(
        "url = \"{}\"\nrequest = \"POST\"\nheader = \"content-type: application/json\"\ndata = \"{}\"\n",
        curl_escape(&spec.url),
        curl_escape(&spec.body)
    ));
    if !spec.token.trim().is_empty() {
        if spec.token.contains('\n') || spec.token.contains('\r') {
            return Err("payment token contains a newline".to_owned());
        }
        config.push_str(&format!(
            "header = \"Authorization: Bearer {}\"\n",
            curl_escape(spec.token.trim())
        ));
    }
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|error| format!("curl config: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl: {error}"))?;
    let status = String::from_utf8_lossy(&output.stdout);
    let status = status.trim().parse::<u16>().unwrap_or(0);
    Ok((200..=299).contains(&status))
}

fn curl_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

// ---------------------------------------------------------------------------
// Fake transport (unit tests)
// ---------------------------------------------------------------------------

/// One scripted command reply.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct FakeRule {
    /// Substring of the script.
    pub needle: String,
    /// Exit status.
    pub status: i32,
    /// stdout.
    pub stdout: String,
    /// stderr.
    pub stderr: String,
}

/// One recorded command.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeCommand {
    /// Script.
    pub script: String,
    /// Through sudo.
    pub privileged: bool,
}

/// A scripted transport: rules match command text; load/probe/payment summaries are queued.
#[cfg(test)]
pub struct FakeTransport {
    rules: Vec<FakeRule>,
    commands: Arc<Mutex<Vec<FakeCommand>>>,
    uploads: Arc<Mutex<Vec<(String, usize)>>>,
    sentinel: Option<String>,
    loads: VecDeque<LoadSummary>,
    probes: VecDeque<Vec<HttpProbeSummary>>,
    payments: VecDeque<PaymentLoadSummary>,
}

#[cfg(test)]
impl FakeTransport {
    /// A transport that answers the no-op scenario like a converged development box.
    #[must_use]
    pub fn clean_noop() -> Self {
        let mut transport = Self {
            rules: Vec::new(),
            commands: Arc::new(Mutex::new(Vec::new())),
            uploads: Arc::new(Mutex::new(Vec::new())),
            sentinel: None,
            loads: VecDeque::new(),
            probes: VecDeque::new(),
            payments: VecDeque::new(),
        };
        transport.rules.push(FakeRule {
            needle: "provision apply".to_owned(),
            status: 0,
            stdout: concat!(
                "{\"schema\":\"pgctl.provision-plan/v1\",\"hosts\":[]}\n",
                "{\"hosts\":[{\"host\":\"db-1\",\"changed\":[],\"skipped\":[\"pgbouncer-ini\",\"apply-cluster\",\"redis-conf\",\"minio-bucket\"],\"facts\":[],\"restarts\":[],\"converged\":true}]}\n"
            )
            .to_owned(),
            stderr: String::new(),
        });
        transport.rules.push(FakeRule {
            needle: "pg_postmaster_start_time".to_owned(),
            status: 0,
            stdout: "pg_start=1\npg_pending_restart=0\npg_archive_command=abc\npgbouncer=11:22\nminio=33:44\npg-backup-daemon=55:66\nnginx=77:88\nredis_run_id=run-1\n"
                .to_owned(),
            stderr: String::new(),
        });
        transport.rules.push(FakeRule {
            needle: "systemctl list-units".to_owned(),
            status: 0,
            stdout: "pg-core-back.service loaded active running\npg-admin-back.service loaded active running\n"
                .to_owned(),
            stderr: String::new(),
        });
        transport.rules.push(FakeRule {
            needle: "for u in redis-server redis valkey".to_owned(),
            status: 0,
            stdout: "redis-server\n".to_owned(),
            stderr: String::new(),
        });
        transport
    }

    /// Record every command for assertions.
    #[must_use]
    pub fn commands(&self) -> Arc<Mutex<Vec<FakeCommand>>> {
        Arc::clone(&self.commands)
    }

    /// Uploads performed.
    #[must_use]
    pub fn uploads(&self) -> Arc<Mutex<Vec<(String, usize)>>> {
        Arc::clone(&self.uploads)
    }

    /// Make the deploy whose derived env path contains `name` fail.
    pub fn fail_deploy(&mut self, name: &str) {
        self.rules.insert(
            0,
            FakeRule {
                needle: format!("deploy.{name}.env"),
                status: 1,
                stdout: "boom\n".to_owned(),
                stderr: "deploy failed\n".to_owned(),
            },
        );
    }

    /// Queue a load summary.
    pub fn queue_load(&mut self, summary: LoadSummary) {
        self.loads.push_back(summary);
    }

    /// Queue probe summaries.
    pub fn queue_probes(&mut self, summaries: Vec<HttpProbeSummary>) {
        self.probes.push_back(summaries);
    }

    /// Queue a payment summary.
    pub fn queue_payments(&mut self, summary: PaymentLoadSummary) {
        self.payments.push_back(summary);
    }
}

#[cfg(test)]
impl StressTransport for FakeTransport {
    fn exec(
        &mut self,
        script: &str,
        privileged: bool,
        _timeout: Duration,
    ) -> Result<CommandOutput, String> {
        if let Ok(mut commands) = self.commands.lock() {
            commands.push(FakeCommand {
                script: script.to_owned(),
                privileged,
            });
        }
        if let Some(rest) = script.split("SET stress:sentinel ").nth(1) {
            self.sentinel = Some(rest.trim().to_owned());
            return Ok(CommandOutput {
                status: 0,
                stdout: b"OK\n".to_vec(),
                stderr: Vec::new(),
            });
        }
        if script.contains("GET stress:sentinel") {
            return Ok(CommandOutput {
                status: 0,
                stdout: format!(
                    "{}\n",
                    self.sentinel
                        .clone()
                        .unwrap_or_else(|| "missing".to_owned())
                )
                .into_bytes(),
                stderr: Vec::new(),
            });
        }
        for rule in &self.rules {
            if script.contains(rule.needle.as_str()) {
                return Ok(CommandOutput {
                    status: rule.status,
                    stdout: rule.stdout.clone().into_bytes(),
                    stderr: rule.stderr.clone().into_bytes(),
                });
            }
        }
        Ok(CommandOutput {
            status: 0,
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }

    fn upload(&mut self, remote: &str, _mode: u32, data: &[u8]) -> Result<(), String> {
        if let Ok(mut uploads) = self.uploads.lock() {
            uploads.push((remote.to_owned(), data.len()));
        }
        Ok(())
    }

    fn start_db_load(&mut self, _spec: &DbLoadSpec) -> Result<Box<dyn LoadHandle>, String> {
        let summary = self.loads.pop_front().unwrap_or(LoadSummary {
            workers: 1,
            ..LoadSummary::default()
        });
        Ok(Box::new(FakeLoad { summary }))
    }

    fn start_http_probe(
        &mut self,
        urls: &[String],
        _interval: Duration,
    ) -> Result<Box<dyn ProbeHandle>, String> {
        let summaries = self.probes.pop_front().unwrap_or_else(|| {
            urls.iter()
                .map(|url| HttpProbeSummary {
                    url: url.clone(),
                    ..HttpProbeSummary::default()
                })
                .collect()
        });
        Ok(Box::new(FakeProbe { summaries }))
    }

    fn start_payment_load(
        &mut self,
        _spec: &PaymentLoadSpec,
    ) -> Result<Box<dyn PaymentLoadHandle>, String> {
        Ok(Box::new(FakePayment {
            summary: self.payments.pop_front().unwrap_or_default(),
        }))
    }

    fn sleep(&mut self, _duration: Duration) {}
}

#[cfg(test)]
struct FakeLoad {
    summary: LoadSummary,
}

#[cfg(test)]
impl LoadHandle for FakeLoad {
    fn snapshot(&mut self) -> LoadSnapshot {
        LoadSnapshot {
            queries: self.summary.queries,
            errors: self.summary.errors,
        }
    }

    fn stop(self: Box<Self>) -> LoadSummary {
        self.summary
    }
}

#[cfg(test)]
struct FakeProbe {
    summaries: Vec<HttpProbeSummary>,
}

#[cfg(test)]
impl ProbeHandle for FakeProbe {
    fn stop(self: Box<Self>) -> Vec<HttpProbeSummary> {
        self.summaries
    }
}

#[cfg(test)]
struct FakePayment {
    summary: PaymentLoadSummary,
}

#[cfg(test)]
impl PaymentLoadHandle for FakePayment {
    fn snapshot(&mut self) -> PaymentSnapshot {
        PaymentSnapshot {
            requests: self.summary.requests,
            failures: self.summary.failures,
        }
    }

    fn stop(self: Box<Self>) -> PaymentLoadSummary {
        self.summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_urls_parse_ipv4_ipv6_and_paths() {
        assert_eq!(
            parse_http_url("http://127.0.0.1:8080/api/health").expect("url"),
            HttpUrl {
                host: "127.0.0.1".to_owned(),
                port: 8080,
                path: "/api/health".to_owned(),
            }
        );
        assert_eq!(
            parse_http_url("http://example.test").expect("url"),
            HttpUrl {
                host: "example.test".to_owned(),
                port: 80,
                path: "/".to_owned(),
            }
        );
        assert_eq!(
            parse_http_url("http://[::1]:8081/x").expect("url"),
            HttpUrl {
                host: "::1".to_owned(),
                port: 8081,
                path: "/x".to_owned(),
            }
        );
        assert!(parse_http_url("https://example.test").is_err());
        assert!(parse_http_url("http://").is_err());
        assert!(parse_http_url("http://[::1/x").is_err());
    }

    #[test]
    fn outage_windows_cover_open_and_closed_failures() {
        assert_eq!(outage_windows(&[], 0), Vec::<u64>::new());
        assert_eq!(
            outage_windows(&[(0, true), (10, false), (30, true), (40, false)], 100),
            vec![20, 60]
        );
        assert_eq!(outage_windows(&[(10, false)], 90), vec![80]);
    }

    #[test]
    fn down_statuses_match_the_typescript_contract() {
        assert!(is_down(None));
        for status in [502, 503, 504] {
            assert!(is_down(Some(status)));
        }
        for status in [200, 401, 403, 500, 501] {
            assert!(!is_down(Some(status)), "{status}");
        }
    }

    #[test]
    fn pgpass_values_are_escaped() {
        assert_eq!(
            pgpass_line("127.0.0.1", 6432, "db", "user", "p:a\\ss"),
            "127.0.0.1:6432:db:user:p\\:a\\\\ss"
        );
    }

    #[test]
    fn curl_config_values_are_escaped() {
        assert_eq!(curl_escape("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(curl_escape("plain"), "plain");
    }

    #[test]
    fn the_fake_transport_round_trips_the_sentinel() {
        let mut transport = FakeTransport::clean_noop();
        let output = transport
            .exec(
                "REDISCLI_AUTH='x' redis-cli -p 6379 SET stress:sentinel abc123",
                true,
                Duration::from_secs(1),
            )
            .expect("set");
        assert!(output.success());
        let output = transport
            .exec(
                "REDISCLI_AUTH='x' redis-cli -p 6379 GET stress:sentinel",
                true,
                Duration::from_secs(1),
            )
            .expect("get");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "abc123");
    }

    #[test]
    fn ssh_targets_come_from_the_document() {
        let mut env = BTreeMap::new();
        env.insert("PG_SSH_HOST".to_owned(), "127.0.0.2".to_owned());
        env.insert("PG_SSH_USER".to_owned(), "deploy".to_owned());
        env.insert("PG_SSH_PORT".to_owned(), "2222".to_owned());
        env.insert("PG_SSH_KEY_PATH".to_owned(), "~/.ssh/id".to_owned());
        let target = SshTransport::target_from_env(&env).expect("target");
        assert_eq!(target.address, "127.0.0.2");
        assert_eq!(target.user, "deploy");
        assert_eq!(target.port, 2222);
        assert!(target.key_path.is_some());

        env.insert("PG_SSH_PORT".to_owned(), "nope".to_owned());
        assert!(SshTransport::target_from_env(&env).is_err());
    }
}
