//! Listener helpers for the single-node zero-downtime handoff (chapter 7 §10).
//!
//! `PGCTL_LISTEN_REUSE_PORT` makes the service listener share its port with the incoming
//! `@next` instance (`SO_REUSEPORT`); `PGCTL_READINESS_PORT` exposes a loopback-only
//! `GET /health` / `GET /ready` endpoint that reports the release id, so `pgctl` can verify the
//! new instance before it switches the per-service current link.
//!
//! Absent environment variables mean the historical plain bind with no readiness listener.

#![forbid(unsafe_code)]

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};

/// Default accept backlog for a handoff-capable listener (ntex's default too).
const LISTEN_BACKLOG: i32 = 1024;
/// Maximum HTTP request head the readiness listener reads before answering `400`.
const MAX_READINESS_REQUEST_BYTES: usize = 8 * 1024;
/// Read/write timeout of one readiness connection.
const READINESS_IO_TIMEOUT: Duration = Duration::from_secs(2);

/// Listener settings read from `PGCTL_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListenerOptions {
    /// Set `SO_REUSEPORT` and bind beside an existing instance on the same port.
    pub reuse_port: bool,
    /// Serve the loopback readiness endpoint on this port.
    pub readiness_port: Option<u16>,
}

/// Parse the two listener variables. This is pure so every binary's boot path is testable.
///
/// Accepted true values: `1`, `true`, `yes`, `on` (case-insensitive). False: `0`, `false`, `no`,
/// `off`, or unset. A readiness port must be `1..=65535`; `0` is rejected because an ephemeral
/// readiness port cannot be probed by pgctl.
pub fn parse_listener_options(
    reuse_port: Option<&str>,
    readiness_port: Option<&str>,
) -> Result<ListenerOptions, String> {
    let reuse_port = match reuse_port.map(str::trim).filter(|value| !value.is_empty()) {
        None => false,
        Some(value) => match value.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => {
                return Err(format!(
                    "PGCTL_LISTEN_REUSE_PORT must be 1/true/yes/on or 0/false/no/off, got '{value}'"
                ));
            }
        },
    };

    let readiness_port = match readiness_port
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(value) => {
            let port: u16 = value.parse().map_err(|_| {
                format!("PGCTL_READINESS_PORT must be a port 1-65535, got '{value}'")
            })?;
            if port == 0 {
                return Err(
                    "PGCTL_READINESS_PORT must be a port 1-65535 (0 is not probeable)".to_owned(),
                );
            }
            Some(port)
        }
    };

    Ok(ListenerOptions {
        reuse_port,
        readiness_port,
    })
}

/// Read and parse [`ListenerOptions`] from the process environment.
pub fn listener_options_from_env() -> Result<ListenerOptions, String> {
    parse_listener_options(
        std::env::var("PGCTL_LISTEN_REUSE_PORT").ok().as_deref(),
        std::env::var("PGCTL_READINESS_PORT").ok().as_deref(),
    )
}

/// Reject a readiness port that collides with the public service port.
pub fn validate_readiness_port(service_port: u16, options: ListenerOptions) -> Result<(), String> {
    if options.readiness_port == Some(0) {
        return Err("PGCTL_READINESS_PORT must be a port 1-65535".to_owned());
    }
    if options.readiness_port == Some(service_port) {
        return Err(format!(
            "PGCTL_READINESS_PORT ({service_port}) must differ from the service port"
        ));
    }
    Ok(())
}

/// Resolve `host:port` to one socket address (the first result, matching a plain bind).
pub fn resolve_bind_addr(host: &str, port: u16) -> io::Result<SocketAddr> {
    (host, port).to_socket_addrs()?.next().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{host}:{port} resolved to no socket address"),
        )
    })
}

/// Create the service listener.
///
/// Without `reuse_port` this is the historical plain bind (plus ntex's nonblocking requirement).
/// With `reuse_port` the socket sets `SO_REUSEADDR` and `SO_REUSEPORT`, binds and listens with a
/// 1024 backlog, so `@next` can bind the same address beside the current instance.
pub fn service_listener(host: &str, port: u16, reuse_port: bool) -> io::Result<TcpListener> {
    if reuse_port {
        let address = resolve_bind_addr(host, port)?;
        reuse_port_listener(address).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("bind {address} with SO_REUSEPORT: {error}"),
            )
        })
    } else {
        let listener = TcpListener::bind((host, port)).map_err(|error| {
            io::Error::new(error.kind(), format!("bind {host}:{port}: {error}"))
        })?;
        listener.set_nonblocking(true)?;
        Ok(listener)
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
fn configure_reuse_port(socket: &Socket, addr: SocketAddr) -> io::Result<()> {
    socket
        .set_reuse_port(true)
        .map_err(|error| io::Error::new(error.kind(), format!("SO_REUSEPORT on {addr}: {error}")))
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
fn configure_reuse_port(_socket: &Socket, _addr: SocketAddr) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "SO_REUSEPORT is not available on this platform ({})",
            std::env::consts::OS
        ),
    ))
}

/// Bind a reusable TCP listener on `addr`.
///
/// The socket is a stream socket with `SO_REUSEADDR` and, where the platform supports it,
/// `SO_REUSEPORT`; it is listening and nonblocking. A platform without `SO_REUSEPORT` returns
/// `io::ErrorKind::Unsupported` with an explicit message.
pub fn reuse_port_listener(addr: SocketAddr) -> io::Result<TcpListener> {
    let domain = if addr.is_ipv4() {
        Domain::IPV4
    } else {
        Domain::IPV6
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true).map_err(|error| {
        io::Error::new(error.kind(), format!("SO_REUSEADDR on {addr}: {error}"))
    })?;

    configure_reuse_port(&socket, addr)?;

    let address = socket2::SockAddr::from(addr);
    socket.bind(&address)?;
    socket.listen(LISTEN_BACKLOG)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// Bind the readiness endpoint to `127.0.0.1:<port>` (never a wildcard address).
pub fn readiness_listener(port: u16) -> io::Result<TcpListener> {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))?;
    listener.set_nonblocking(false)?;
    Ok(listener)
}

/// Start the loopback readiness endpoint on a dedicated thread.
///
/// The listener is bound synchronously, so a successful return means `ExecStartPost` can connect.
/// The thread only answers `GET /health` and `GET /ready`; it never logs request bytes.
pub fn spawn_readiness_listener(port: u16, release: String) -> io::Result<()> {
    let listener = readiness_listener(port).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("bind readiness 127.0.0.1:{port}: {error}"),
        )
    })?;
    spawn_readiness_on(listener, release)
}

fn spawn_readiness_on(listener: TcpListener, release: String) -> io::Result<()> {
    let body = serde_json::json!({"status": "ok", "release": release}).to_string();
    std::thread::Builder::new()
        .name("pg-readiness".to_owned())
        .spawn(move || readiness_loop(listener, body))
        .map(|_| ())
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("spawn readiness listener thread: {error}"),
            )
        })
}

fn readiness_loop(listener: TcpListener, body: String) {
    loop {
        match listener.accept() {
            Ok((stream, _peer)) => handle_readiness(stream, &body),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

fn handle_readiness(mut stream: TcpStream, body: &str) {
    let _ = stream.set_read_timeout(Some(READINESS_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READINESS_IO_TIMEOUT));
    let (status, response_body) = match read_request_line(&mut stream) {
        RequestLine::Ok => (200, body),
        RequestLine::NotFound => (404, "{\"error\":\"not_found\"}"),
        RequestLine::Malformed => (400, "{\"error\":\"bad_request\"}"),
    };
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\ncache-control: no-store\r\n\r\n{response_body}",
        response_body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

enum RequestLine {
    Ok,
    NotFound,
    Malformed,
}

fn read_request_line(stream: &mut TcpStream) -> RequestLine {
    let mut buffer = [0_u8; MAX_READINESS_REQUEST_BYTES];
    let mut used = 0;
    loop {
        if used == buffer.len() {
            return RequestLine::Malformed;
        }
        match stream.read(&mut buffer[used..]) {
            Ok(0) => return RequestLine::Malformed,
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
            Err(_) => return RequestLine::Malformed,
        }
    }
    let first_line_end = buffer[..used]
        .windows(2)
        .position(|window| window == b"\r\n")
        .unwrap_or(used);
    let Ok(line) = std::str::from_utf8(&buffer[..first_line_end]) else {
        return RequestLine::Malformed;
    };
    let mut parts = line.split_ascii_whitespace();
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return RequestLine::Malformed;
    };
    if !version.starts_with("HTTP/1.") {
        return RequestLine::Malformed;
    }
    let path = target.split('?').next().unwrap_or(target);
    if method == "GET" && matches!(path, "/health" | "/ready") {
        RequestLine::Ok
    } else {
        RequestLine::NotFound
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Shutdown;

    fn request(port: u16, raw: &[u8]) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let _ = stream.write_all(raw);
        let _ = stream.shutdown(Shutdown::Write);
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        response
    }

    #[test]
    fn listener_options_default_to_the_plain_bind() {
        assert_eq!(
            parse_listener_options(None, None).expect("default"),
            ListenerOptions::default()
        );
        assert_eq!(
            parse_listener_options(Some("0"), Some("")).expect("false"),
            ListenerOptions::default()
        );
    }

    #[test]
    fn listener_options_parse_true_and_the_readiness_port() {
        for value in ["1", "true", "TRUE", "yes", "on"] {
            let options = parse_listener_options(Some(value), Some("44001")).expect(value);
            assert!(options.reuse_port, "{value}");
            assert_eq!(options.readiness_port, Some(44_001));
        }
        for value in ["0", "false", "no", "off"] {
            assert!(
                !parse_listener_options(Some(value), None)
                    .expect(value)
                    .reuse_port
            );
        }
    }

    #[test]
    fn listener_options_refuse_malformed_values() {
        assert!(parse_listener_options(Some("maybe"), None).is_err());
        assert!(parse_listener_options(None, Some("0")).is_err());
        assert!(parse_listener_options(None, Some("65536")).is_err());
        assert!(parse_listener_options(None, Some("abc")).is_err());
        assert!(validate_readiness_port(
            4000,
            ListenerOptions {
                reuse_port: true,
                readiness_port: Some(4000),
            }
        )
        .is_err());
        assert!(validate_readiness_port(
            4000,
            ListenerOptions {
                reuse_port: true,
                readiness_port: Some(44000),
            }
        )
        .is_ok());
    }

    #[test]
    fn readiness_listener_is_loopback_only() {
        let listener = readiness_listener(0).expect("bind readiness");
        assert_eq!(
            listener.local_addr().expect("addr").ip(),
            std::net::IpAddr::from([127, 0, 0, 1])
        );
    }

    #[test]
    fn readiness_endpoint_answers_health_and_ready() {
        let listener = readiness_listener(0).expect("bind readiness");
        let port = listener.local_addr().expect("addr").port();
        spawn_readiness_on(listener, "2-bbb".to_owned()).expect("spawn");

        for path in ["/health", "/ready", "/health?probe=1"] {
            let response = request(
                port,
                format!("GET {path} HTTP/1.1\r\nhost: localhost\r\n\r\n").as_bytes(),
            );
            assert!(
                response.starts_with("HTTP/1.1 200 OK"),
                "{path}: {response}"
            );
            assert!(response.contains("\"status\":\"ok\""), "{path}: {response}");
            assert!(
                response.contains("\"release\":\"2-bbb\""),
                "{path}: {response}"
            );
        }

        let response = request(port, b"GET /nope HTTP/1.1\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");

        let response = request(port, b"POST /health HTTP/1.1\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{response}");

        let response = request(port, b"NOT A REQUEST\r\n\r\n");
        assert!(
            response.starts_with("HTTP/1.1 400 Bad Request"),
            "{response}"
        );
    }

    #[test]
    fn readiness_endpoint_bounds_the_request_head() {
        let listener = readiness_listener(0).expect("bind readiness");
        let port = listener.local_addr().expect("addr").port();
        spawn_readiness_on(listener, "2-bbb".to_owned()).expect("spawn");
        let huge = vec![b'A'; MAX_READINESS_REQUEST_BYTES + 64];
        let response = request(port, &huge);
        assert!(
            response.starts_with("HTTP/1.1 400 Bad Request"),
            "{response}"
        );
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    #[test]
    fn two_reuse_port_listeners_can_share_one_port() {
        let first = reuse_port_listener(SocketAddr::from(([127, 0, 0, 1], 0))).expect("first");
        let address = first.local_addr().expect("addr");
        let second = reuse_port_listener(address).expect("second");
        assert_eq!(
            second.local_addr().expect("second addr").port(),
            address.port()
        );
    }

    #[test]
    fn service_listener_honours_the_flag() {
        let plain = service_listener("127.0.0.1", 0, false).expect("plain");
        assert!(plain.local_addr().expect("addr").port() > 0);

        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        ))]
        {
            let first = service_listener("127.0.0.1", 0, true).expect("first reuse");
            let port = first.local_addr().expect("addr").port();
            let second = service_listener("127.0.0.1", port, true).expect("second reuse");
            assert_eq!(second.local_addr().expect("addr").port(), port);
        }
    }
}
