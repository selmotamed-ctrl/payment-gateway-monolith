//! Small per-host SSH session pool used by `pgctl up --fast`.
//!
//! Fast deploys reuse one authenticated SSH session per host across the preflight probe, upload
//! and activation stages instead of paying a new TCP + key-exchange + public-key handshake for
//! every stage. Sessions are only pooled within a single `pgctl` run; nothing is persisted.
//!
//! The pool never hides a broken session: a caller that receives an error closes and drops the
//! session, and the next `take_or_connect` performs a fresh connection. Host-key pinning and
//! sudo material stay owned by the caller (`RemoteRunner`), exactly like an unpooled connection.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use crate::ssh::RemoteRunner;

/// A small, thread-safe map of live [`RemoteRunner`] sessions keyed by host name.
#[derive(Default)]
pub struct HostSessionPool {
    sessions: Mutex<BTreeMap<String, RemoteRunner>>,
}

impl HostSessionPool {
    /// Empty pool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> Result<MutexGuard<'_, BTreeMap<String, RemoteRunner>>, String> {
        self.sessions
            .lock()
            .map_err(|_| "SSH session pool lock was poisoned".to_owned())
    }

    /// Remove and return a pooled session for `host`, if one is still open.
    pub fn take(&self, host: &str) -> Option<RemoteRunner> {
        self.lock().ok()?.remove(host)
    }

    /// Return a healthy session to the pool, replacing (and closing) any older one.
    pub fn put(&self, host: &str, runner: RemoteRunner) {
        if let Ok(mut guard) = self.lock() {
            if let Some(mut previous) = guard.insert(host.to_owned(), runner) {
                let _ = previous.close();
            }
        }
    }

    /// Close every pooled session (called at the end of the run and on failure paths).
    pub fn close_all(&self) {
        if let Ok(mut guard) = self.lock() {
            for (_, mut runner) in std::mem::take(&mut *guard) {
                let _ = runner.close();
            }
        }
    }

    /// Number of pooled sessions (status/diagnostic use).
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().map_or(0, |guard| guard.len())
    }

    /// True when no session is pooled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Drop for HostSessionPool {
    fn drop(&mut self) {
        if let Ok(guard) = self.sessions.get_mut() {
            for runner in guard.values_mut() {
                let _ = runner.close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::transport::{CommandOutput, CommandSpec, HostKey, Transport, TransportError};
    use std::collections::VecDeque;

    struct StubTransport {
        outputs: VecDeque<CommandOutput>,
    }

    impl Transport for StubTransport {
        fn run(&mut self, _command: &CommandSpec) -> Result<CommandOutput, TransportError> {
            Ok(self.outputs.pop_front().unwrap_or(CommandOutput {
                status: 0,
                stdout: Vec::new(),
                stderr: Vec::new(),
            }))
        }

        fn download(
            &mut self,
            _remote: &str,
            _max_bytes: usize,
        ) -> Result<Vec<u8>, TransportError> {
            Ok(Vec::new())
        }

        fn server_key(&mut self) -> Result<HostKey, TransportError> {
            Ok(HostKey {
                algorithm: "ssh-ed25519".to_owned(),
                fingerprint: "SHA256:test".to_owned(),
            })
        }

        fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
    }

    fn runner() -> RemoteRunner {
        RemoteRunner::from_transport(
            Box::new(StubTransport {
                outputs: VecDeque::new(),
            }),
            None,
        )
    }

    #[test]
    fn put_take_and_close_round_trip() {
        let pool = HostSessionPool::new();
        assert!(pool.is_empty());
        assert!(pool.take("app-1").is_none());
        pool.put("app-1", runner());
        assert_eq!(pool.len(), 1);
        let taken = pool.take("app-1").expect("pooled session");
        assert!(pool.is_empty());
        pool.put("app-1", taken);
        pool.close_all();
        assert!(pool.is_empty());
    }

    #[test]
    fn a_second_put_replaces_the_previous_session() {
        let pool = HostSessionPool::new();
        pool.put("db-1", runner());
        pool.put("db-1", runner());
        assert_eq!(pool.len(), 1);
        let _ = pool.take("db-1");
        assert!(pool.is_empty());
    }

    #[test]
    fn hosts_are_isolated() {
        let pool = HostSessionPool::new();
        pool.put("app-1", runner());
        pool.put("app-2", runner());
        assert_eq!(pool.len(), 2);
        assert!(pool.take("app-1").is_some());
        assert_eq!(pool.len(), 1);
        assert!(pool.take("app-2").is_some());
    }
}
