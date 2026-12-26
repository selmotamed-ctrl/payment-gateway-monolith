//! Redis endpoint resolution.
//!
//! Port of `core-back/lib/storageEngine/index.ts:84-90` and `core-back/index.ts:249`:
//! `REDIS_URL` wins; otherwise the first non-empty `REDIS_NODES` entry is prefixed with
//! `redis://`. An absent endpoint means "no Redis" (the TS services fall back to memory or skip
//! the transport), which is an error only when the caller requires Redis.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RedisEndpointError {
    /// `REDIS_URL` was absent/blank and `REDIS_NODES` had no entry.
    #[error("REDIS_URL and REDIS_NODES are both empty")]
    MissingEndpoint,
}

/// Optional TLS material used when opening `rediss://` clients against a private CA
/// (`REDIS_CA_CERT_PATH` and optional mTLS client cert/key).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedisTlsConfig {
    pub ca_cert_path: Option<PathBuf>,
    pub client_cert_path: Option<PathBuf>,
    pub client_key_path: Option<PathBuf>,
}

impl RedisTlsConfig {
    /// Build a [`RedisTlsConfig`] when at least one non-empty path is present.
    #[must_use]
    pub fn from_env_paths(
        ca_cert_path: Option<&str>,
        client_cert_path: Option<&str>,
        client_key_path: Option<&str>,
    ) -> Option<Self> {
        let to_path = |raw: Option<&str>| {
            raw.map(str::trim)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let cfg = Self {
            ca_cert_path: to_path(ca_cert_path),
            client_cert_path: to_path(client_cert_path),
            client_key_path: to_path(client_key_path),
        };
        if cfg.ca_cert_path.is_some()
            || cfg.client_cert_path.is_some()
            || cfg.client_key_path.is_some()
        {
            Some(cfg)
        } else {
            None
        }
    }
}

#[derive(Debug, Error)]
pub enum RedisClientError {
    #[error("failed reading Redis TLS file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("partial Redis mTLS client config: both client cert and key paths are required")]
    IncompleteClientCert,
    #[error("Redis client error: {0}")]
    Redis(#[from] redis::RedisError),
}

/// Build a [`redis::Client`] supporting both `redis://` and `rediss://` with custom CA / mTLS
/// certificates loaded from disk when supplied.
pub fn build_redis_client(
    url: &str,
    tls: Option<&RedisTlsConfig>,
) -> Result<redis::Client, RedisClientError> {
    let trimmed = url.trim();
    if trimmed.starts_with("rediss://") {
        if let Some(tls) = tls {
            let root_cert = match &tls.ca_cert_path {
                Some(path) => Some(std::fs::read(path).map_err(|source| RedisClientError::Io {
                    path: path.display().to_string(),
                    source,
                })?),
                None => None,
            };
            let client_tls = match (&tls.client_cert_path, &tls.client_key_path) {
                (Some(cert_path), Some(key_path)) => Some(redis::ClientTlsConfig {
                    client_cert: std::fs::read(cert_path).map_err(|source| {
                        RedisClientError::Io {
                            path: cert_path.display().to_string(),
                            source,
                        }
                    })?,
                    client_key: std::fs::read(key_path).map_err(|source| RedisClientError::Io {
                        path: key_path.display().to_string(),
                        source,
                    })?,
                }),
                (None, None) => None,
                _ => return Err(RedisClientError::IncompleteClientCert),
            };
            if root_cert.is_some() || client_tls.is_some() {
                return Ok(redis::Client::build_with_tls(
                    trimmed,
                    redis::TlsCertificates {
                        client_tls,
                        root_cert,
                    },
                )?);
            }
        }
    }
    Ok(redis::Client::open(trimmed)?)
}

/// The resolved Redis URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedisEndpoint;

impl RedisEndpoint {
    /// Resolve `REDIS_URL` else the first entry of `REDIS_NODES`.
    pub fn resolve(
        redis_url: Option<&str>,
        redis_nodes: Option<&str>,
    ) -> Result<String, RedisEndpointError> {
        Self::resolve_with_tls(redis_url, redis_nodes, false)
    }

    /// Resolve `REDIS_URL` else the first entry of `REDIS_NODES` with `rediss://` when
    /// `tls_enabled` is true.
    pub fn resolve_with_tls(
        redis_url: Option<&str>,
        redis_nodes: Option<&str>,
        tls_enabled: bool,
    ) -> Result<String, RedisEndpointError> {
        if let Some(url) = redis_url.map(str::trim).filter(|value| !value.is_empty()) {
            return Ok(url.to_owned());
        }

        if let Some(node) = redis_nodes
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .find(|node| !node.is_empty())
        {
            let scheme = if tls_enabled { "rediss" } else { "redis" };
            return Ok(format!("{scheme}://{node}"));
        }

        Err(RedisEndpointError::MissingEndpoint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_wins_over_nodes() {
        let resolved = RedisEndpoint::resolve(Some("redis://cache:6379"), Some("10.0.0.1:6390"));
        assert_eq!(resolved, Ok("redis://cache:6379".to_owned()));
    }

    #[test]
    fn first_node_is_prefixed_and_trimmed() {
        let resolved = RedisEndpoint::resolve(None, Some(" 10.0.0.1:6390 , 10.0.0.2:6390"));
        assert_eq!(resolved, Ok("redis://10.0.0.1:6390".to_owned()));
    }

    #[test]
    fn blank_entries_are_skipped() {
        let resolved = RedisEndpoint::resolve(None, Some(" , ,10.0.0.9:6379"));
        assert_eq!(resolved, Ok("redis://10.0.0.9:6379".to_owned()));
    }

    #[test]
    fn blank_url_falls_back_to_nodes() {
        let resolved = RedisEndpoint::resolve(Some("   "), Some("cache:6379"));
        assert_eq!(resolved, Ok("redis://cache:6379".to_owned()));
    }

    #[test]
    fn missing_endpoint_is_an_error() {
        assert_eq!(
            RedisEndpoint::resolve(None, None),
            Err(RedisEndpointError::MissingEndpoint)
        );
        assert_eq!(
            RedisEndpoint::resolve(Some(""), Some(" , ")),
            Err(RedisEndpointError::MissingEndpoint)
        );
    }

    #[test]
    fn resolve_with_tls_uses_rediss_for_nodes() {
        assert_eq!(
            RedisEndpoint::resolve_with_tls(None, Some("10.0.0.40:6379"), true),
            Ok("rediss://10.0.0.40:6379".to_owned())
        );
        assert_eq!(
            RedisEndpoint::resolve_with_tls(
                Some("redis://127.0.0.1:6379"),
                Some("10.0.0.40:6379"),
                true
            ),
            Ok("redis://127.0.0.1:6379".to_owned())
        );
    }

    #[test]
    fn build_redis_client_validates_tls_paths_and_accepts_pem() {
        let missing = RedisTlsConfig {
            ca_cert_path: Some(PathBuf::from("/nonexistent/ca.crt")),
            client_cert_path: None,
            client_key_path: None,
        };
        assert!(matches!(
            build_redis_client("rediss://127.0.0.1:6379", Some(&missing)),
            Err(RedisClientError::Io { .. })
        ));

        let partial = RedisTlsConfig {
            ca_cert_path: None,
            client_cert_path: Some(PathBuf::from("/tmp/only-cert.pem")),
            client_key_path: None,
        };
        assert!(matches!(
            build_redis_client("rediss://127.0.0.1:6379", Some(&partial)),
            Err(RedisClientError::IncompleteClientCert)
        ));

        let plain = build_redis_client("redis://127.0.0.1:6379", Some(&missing));
        assert!(plain.is_ok());
    }

    #[test]
    fn from_env_paths_preserves_incomplete_mtls_pairs_to_fail_closed() {
        assert_eq!(RedisTlsConfig::from_env_paths(None, None, None), None);
        let cert_only = RedisTlsConfig::from_env_paths(None, Some("/tmp/only-cert.pem"), None)
            .expect("cert-only config must be returned");
        assert!(matches!(
            build_redis_client("rediss://127.0.0.1:6379", Some(&cert_only)),
            Err(RedisClientError::IncompleteClientCert)
        ));
        let key_only = RedisTlsConfig::from_env_paths(None, None, Some("/tmp/only-key.pem"))
            .expect("key-only config must be returned");
        assert!(matches!(
            build_redis_client("rediss://127.0.0.1:6379", Some(&key_only)),
            Err(RedisClientError::IncompleteClientCert)
        ));
    }
}
