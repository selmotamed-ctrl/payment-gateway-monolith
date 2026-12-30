//! russh 0.65 client transport (chapter 7 §5).
//!
//! - host-key pinning: the handler rejects any key that does not match the pinned SHA-256
//!   fingerprint; enrolment is the only path that accepts an unknown key (and only to display it);
//! - public-key authentication with the per-node key from `pgctl.toml`;
//! - one channel per command, exit status + stdout/stderr, hard timeout;
//! - sudo uses stdin, never argv (the runner builds the command).

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Config};
use russh::keys::{load_secret_key, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, Disconnect};

use crate::ssh::transport::{
    shell_join, CommandOutput, CommandSpec, HostKey, Transport, TransportError,
};
use crate::ssh::SshTarget;

struct CaptureHandler {
    expected: Option<String>,
    allow_unpinned: bool,
    seen: Arc<Mutex<Option<HostKey>>>,
}

impl client::Handler for CaptureHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let info = host_key_info(server_public_key);
        if let Ok(mut guard) = self.seen.lock() {
            *guard = Some(info.clone());
        }
        match &self.expected {
            Some(expected) => Ok(&info.fingerprint == expected),
            None => Ok(self.allow_unpinned),
        }
    }
}

fn host_key_info(key: &PublicKeyOrCertificate) -> HostKey {
    match key {
        PublicKeyOrCertificate::PublicKey { key, .. } => HostKey {
            algorithm: format!("{:?}", key.algorithm()),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        },
        PublicKeyOrCertificate::Certificate(cert) => HostKey {
            algorithm: "ssh-cert".to_owned(),
            fingerprint: cert.public_key().fingerprint(HashAlg::Sha256).to_string(),
        },
    }
}

/// A russh-backed transport. Owns a current-thread Tokio runtime; all operations are blocking
/// from the CLI's point of view.
pub struct RusshTransport {
    runtime: tokio::runtime::Runtime,
    session: Option<client::Handle<CaptureHandler>>,
    seen: Arc<Mutex<Option<HostKey>>>,
}

impl std::fmt::Debug for RusshTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RusshTransport")
            .field("connected", &self.session.is_some())
            .finish()
    }
}

fn retry_before_host_key(error: &russh::Error, key_seen: bool) -> bool {
    use std::io::ErrorKind;
    !key_seen
        && matches!(error, russh::Error::IO(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::ConnectionReset))
}

type ConnectedSession = (
    tokio::runtime::Runtime,
    client::Handle<CaptureHandler>,
    Arc<Mutex<Option<HostKey>>>,
);

impl RusshTransport {
    /// Complete only the SSH handshake and return the server host key without authenticating.
    ///
    /// Used by `hosts enrol` / `hosts reset` so a freshly reinstalled host can be inspected and
    /// pinned before the deploy user's public key has been authorized.
    pub fn probe_server_key(target: &SshTarget) -> Result<HostKey, TransportError> {
        let (runtime, session, seen) = Self::connect_session(target, None, true)?;
        let key = seen
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .ok_or_else(|| TransportError::HostKeyUnknown {
                fingerprint: "unknown".to_owned(),
            });
        let _ = runtime.block_on(session.disconnect(Disconnect::ByApplication, "", "en"));
        key
    }

    fn connect_session(
        target: &SshTarget,
        expected: Option<String>,
        allow_unpinned: bool,
    ) -> Result<ConnectedSession, TransportError> {
        Self::connect_session_with_options(
            target,
            expected,
            allow_unpinned,
            Duration::from_secs(30),
            true,
        )
    }

    fn connect_session_with_options(
        target: &SshTarget,
        expected: Option<String>,
        allow_unpinned: bool,
        timeout: Duration,
        retry_transient: bool,
    ) -> Result<ConnectedSession, TransportError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| TransportError::io("tokio runtime", error))?;
        let seen = Arc::new(Mutex::new(None));
        let address = target.address.clone();
        let port = target.port;
        let result = runtime.block_on(async {
            // Retry only connection stalls before the first host key when requested. Never repeat
            // host verification, authentication, or a command with side effects.
            let mut delays = [30, 90, 180].into_iter();
            loop {
                let handler = CaptureHandler {
                    expected: expected.clone(),
                    allow_unpinned,
                    seen: Arc::clone(&seen),
                };
                let dial = client::connect(
                    Arc::new(Config::default()),
                    (address.as_str(), port),
                    handler,
                );
                let failure = match tokio::time::timeout(timeout, dial).await {
                    Ok(Ok(session)) => return Ok::<_, TransportError>(session),
                    Ok(Err(error)) => error,
                    Err(_) => russh::Error::IO(std::io::ErrorKind::TimedOut.into()),
                };
                let key_seen = seen.lock().map_or(true, |key| key.is_some());
                if !retry_transient || !retry_before_host_key(&failure, key_seen) {
                    return Err(TransportError::Ssh(failure.to_string()));
                }
                let Some(delay) = delays.next() else {
                    return Err(TransportError::Ssh(failure.to_string()));
                };
                eprintln!(
                    "SSH connection interrupted before host key verification. Retrying in {delay}s."
                );
                tokio::time::sleep(Duration::from_secs(delay)).await;
            }
        });
        match result {
            Ok(session) => Ok((runtime, session, seen)),
            Err(error) => {
                // Prefer a precise host-key error when the handler saw a key but refused it.
                let captured = seen.lock().ok().and_then(|guard| guard.clone());
                match (&expected, captured) {
                    (None, Some(key)) => Err(TransportError::HostKeyUnknown {
                        fingerprint: key.fingerprint,
                    }),
                    (Some(expected), Some(key)) if &key.fingerprint != expected => {
                        Err(TransportError::HostKeyMismatch {
                            expected: expected.clone(),
                            actual: key.fingerprint,
                        })
                    }
                    _ => Err(error),
                }
            }
        }
    }

    /// Connect and authenticate. `expected` is the pinned fingerprint; `allow_unpinned` is only
    /// true for `hosts enrol`.
    pub fn connect(
        target: &SshTarget,
        expected: Option<String>,
        allow_unpinned: bool,
    ) -> Result<Self, TransportError> {
        Self::connect_with_options(
            target,
            expected,
            allow_unpinned,
            Duration::from_secs(30),
            true,
        )
    }

    /// Connect and authenticate with a single bounded handshake attempt and no retry sleeps.
    ///
    /// Used by the firewall auto-revert guard so a dropped port fails fast well before the revert
    /// timer fires (instead of waiting through transient backoff delays until after revert).
    pub fn connect_once(
        target: &SshTarget,
        expected: Option<String>,
        allow_unpinned: bool,
        timeout: Duration,
    ) -> Result<Self, TransportError> {
        Self::connect_with_options(target, expected, allow_unpinned, timeout, false)
    }

    fn connect_with_options(
        target: &SshTarget,
        expected: Option<String>,
        allow_unpinned: bool,
        timeout: Duration,
        retry_transient: bool,
    ) -> Result<Self, TransportError> {
        let key_path = target.key_path.clone().ok_or_else(|| {
            TransportError::Authentication(format!(
                "no ssh_key configured for host {} (set hosts[].ssh_key)",
                target.name
            ))
        })?;
        let key = load_secret_key(crate::util::expand_tilde(&key_path), None).map_err(|error| {
            TransportError::Authentication(format!("{}: {error}", key_path.display()))
        })?;
        let (runtime, mut session, seen) = Self::connect_session_with_options(
            target,
            expected,
            allow_unpinned,
            timeout,
            retry_transient,
        )?;
        let user = target.user.clone();
        let auth_result = runtime.block_on(async {
            let auth = session
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), None))
                .await
                .map_err(|error| TransportError::Ssh(error.to_string()))?;
            if !auth.success() {
                return Err(TransportError::Authentication(
                    "the server rejected the public key".to_owned(),
                ));
            }
            Ok::<_, TransportError>(())
        });
        match auth_result {
            Ok(()) => Ok(Self {
                runtime,
                session: Some(session),
                seen,
            }),
            Err(error) => {
                let _ = runtime.block_on(session.disconnect(Disconnect::ByApplication, "", "en"));
                Err(error)
            }
        }
    }
}

impl Transport for RusshTransport {
    fn run(&mut self, command: &CommandSpec) -> Result<CommandOutput, TransportError> {
        let session = self.session.as_ref().ok_or(TransportError::NotConnected)?;
        let line = shell_join(&command.program, &command.args);
        let stdin = command.stdin.clone();
        let timeout = command.timeout;
        let outcome = self.runtime.block_on(async {
            tokio::time::timeout(timeout, async {
                let mut channel = session
                    .channel_open_session()
                    .await
                    .map_err(|error| TransportError::Ssh(error.to_string()))?;
                channel
                    .exec(true, line)
                    .await
                    .map_err(|error| TransportError::Ssh(error.to_string()))?;
                if let Some(data) = stdin {
                    channel
                        .data_bytes(data)
                        .await
                        .map_err(|error| TransportError::Ssh(error.to_string()))?;
                }
                channel
                    .eof()
                    .await
                    .map_err(|error| TransportError::Ssh(error.to_string()))?;
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                let mut status = -1i32;
                while let Some(message) = channel.wait().await {
                    match message {
                        ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                        ChannelMsg::ExtendedData { data, .. } => stderr.extend_from_slice(&data),
                        ChannelMsg::ExitStatus { exit_status } => status = exit_status as i32,
                        _ => {}
                    }
                }
                Ok::<CommandOutput, TransportError>(CommandOutput {
                    status,
                    stdout,
                    stderr,
                })
            })
            .await
        });
        match outcome {
            Ok(result) => result,
            Err(_) => Err(TransportError::Timeout(timeout)),
        }
    }

    fn download(&mut self, remote: &str, max_bytes: usize) -> Result<Vec<u8>, TransportError> {
        // Bound the remote read so a huge file cannot exhaust memory.
        let limit = max_bytes.saturating_add(1);
        let command = CommandSpec::new(
            "head",
            vec![
                "-c".to_owned(),
                limit.to_string(),
                "--".to_owned(),
                remote.to_owned(),
            ],
            Duration::from_secs(60),
        );
        let output = self.run(&command)?;
        if output.status != 0 {
            return Err(TransportError::Command {
                status: output.status,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        if output.stdout.len() > max_bytes {
            return Err(TransportError::Unsupported(format!(
                "{remote} is larger than {max_bytes} bytes"
            )));
        }
        Ok(output.stdout)
    }

    fn server_key(&mut self) -> Result<HostKey, TransportError> {
        self.seen
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .ok_or_else(|| TransportError::HostKeyUnknown {
                fingerprint: "unknown".to_owned(),
            })
    }

    fn close(&mut self) -> Result<(), TransportError> {
        if let Some(session) = self.session.take() {
            let _ = self
                .runtime
                .block_on(session.disconnect(Disconnect::ByApplication, "", "en"));
        }
        Ok(())
    }
}

impl Drop for RusshTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod handshake_tests {
    use super::*;
    #[test]
    fn only_transient_pre_key_io_failures_can_retry() {
        use std::io::ErrorKind;
        for kind in [ErrorKind::TimedOut, ErrorKind::ConnectionReset] {
            let error = russh::Error::IO(kind.into());
            assert!(retry_before_host_key(&error, false));
            assert!(!retry_before_host_key(&error, true));
        }
        for kind in [
            ErrorKind::PermissionDenied,
            ErrorKind::InvalidData,
            ErrorKind::ConnectionRefused,
        ] {
            assert!(!retry_before_host_key(
                &russh::Error::IO(kind.into()),
                false
            ));
        }
    }

    #[test]
    fn connect_once_times_out_without_retry_backoff() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = std::thread::spawn(move || {
            // Accept and hold the socket open without sending an SSH banner so the handshake times out.
            if let Ok((_stream, _)) = listener.accept() {
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        let target = SshTarget {
            name: "stall".to_owned(),
            address: "127.0.0.1".to_owned(),
            port,
            user: "pgdeploy".to_owned(),
            key_path: None,
            sudo_reference: None,
        };
        let start = std::time::Instant::now();
        let error = match RusshTransport::connect_session_with_options(
            &target,
            None,
            true,
            Duration::from_millis(150),
            false,
        ) {
            Ok(_) => panic!("expected timeout"),
            Err(error) => error,
        };
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_secs(2),
            "connect_once must not enter 30s retry backoff (took {elapsed:?}): {error}"
        );
        let _ = server.join();
    }
}
