//! Loopback Prometheus metrics contract for the Rust services (S-OPS-02, D5-T07).
//!
//! Every Rust binary listens on an independent loopback socket when `METRICS_BIND` is set; the
//! TypeScript services do not export Prometheus text. `pgctl` therefore sets
//! `METRICS_BIND=127.0.0.1:<port>` in the systemd unit (and in the service environment files it
//! renders) **only when the observability stack is deployed** ([`prometheus_enabled`]) and only
//! for a service that implements the endpoint.
//!
//! # Port mapping
//!
//! The base port is `[observability.prometheus].core_metrics_port` (default 9600, validated as a
//! free listener by `pg_deploy_config`). Every other instrumented service uses a fixed offset from
//! that base, so one operator knob moves the whole range and two services that share a host can
//! never pick the same port:
//!
//! | Service | Offset | Default |
//! | :--- | ---: | ---: |
//! | Live core (`pg-core-back*`) | +0 | 9600 |
//! | Sandbox core (`pg-core-sandbox*`) | +1 | 9601 |
//! | Admin edge (`pg-admin-back*`) | +10 | 9610 |
//! | Merchant edge (`pg-merchant-back*`) | +11 | 9611 |
//! | Checkout edge (`pg-checkout-back*`) | +12 | 9612 |
//! | Fake Rails (`pg-fake-rails-back*`) | +13 | 9613 |
//! | Backup daemon (`pg-backup-daemon*`) | +14 | 9614 |
//! | Object storage (`pg-object-storage-daemon*`) | +15 | 9615 |
//!
//! The offsets are deliberately spread: a sandbox core on the same host as a live core gets
//! `base + 1`, while every other tier sits at least ten ports above the base. MinIO keeps its own
//! built-in `/minio/v2/metrics/cluster` endpoint on the S3 listener and is not part of this map.
//!
//! # Why loopback
//!
//! `METRICS_BIND` refuses a non-loopback address (`pg_http::metrics`), so Prometheus can scrape a
//! service only from the same host (or through an SSH tunnel). [`crate::observability`] records
//! that limitation as a plan note when the monitor node differs from the service host.

use pg_deploy_config::PgctlConfig;

/// Environment variable every instrumented Rust binary reads.
pub const METRICS_BIND_ENV: &str = "METRICS_BIND";

/// Loopback host every listener binds to.
pub const METRICS_HOST: &str = "127.0.0.1";

/// Offset of the live core from `observability.prometheus.core_metrics_port`.
pub const LIVE_CORE_OFFSET: u16 = 0;

/// Offset of the sandbox core (`core_metrics_port + 1`, beside a live core on the same host).
pub const SANDBOX_CORE_OFFSET: u16 = 1;

/// Offset of the admin edge.
pub const ADMIN_EDGE_OFFSET: u16 = 10;

/// Offset of the merchant edge.
pub const MERCHANT_EDGE_OFFSET: u16 = 11;

/// Offset of the checkout edge.
pub const CHECKOUT_EDGE_OFFSET: u16 = 12;

/// Offset of Fake Payment Rails.
pub const FAKE_RAILS_OFFSET: u16 = 13;

/// Offset of the backup daemon.
pub const BACKUP_DAEMON_OFFSET: u16 = 14;

/// Offset of the object-storage daemon.
pub const OBJECT_STORAGE_OFFSET: u16 = 15;

/// True when the optional Prometheus stack is deployed.
///
/// The configuration model has one switch for the monitoring stack
/// (`[observability].enabled`); Prometheus, Alertmanager and Grafana are rendered together. A
/// disabled stack leaves `METRICS_BIND` unset, so no service opens an unused listener.
#[must_use]
pub fn prometheus_enabled(config: &PgctlConfig) -> bool {
    config.observability.enabled
}

/// True when the binary behind a planned service name exports Prometheus text.
///
/// This mirrors the implemented endpoints: `core-rs`, `admin-edge`, `merchant-edge`,
/// `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs` and `object-storage-daemon-rs`. MinIO,
/// PostgreSQL, PgBouncer, Redis, Nginx and the observability stack itself are not in this map.
#[must_use]
pub fn service_implements_metrics(service_name: &str) -> bool {
    metrics_offset(service_name).is_some()
}

/// Offset of a service from the metrics base port, when it implements `/metrics`.
#[must_use]
pub fn metrics_offset(service_name: &str) -> Option<u16> {
    // Nginx sites share an edge's prefix (`pg-admin-nginx`) but are not a Rust binary.
    if service_name.ends_with("-nginx") {
        return None;
    }
    // Sandbox first: `pg-core-sandbox` also starts with `pg-core`.
    if service_name.starts_with("pg-core-sandbox") {
        return Some(SANDBOX_CORE_OFFSET);
    }
    if service_name.starts_with("pg-core-back") {
        return Some(LIVE_CORE_OFFSET);
    }
    if service_name.starts_with("pg-admin-back") {
        return Some(ADMIN_EDGE_OFFSET);
    }
    if service_name.starts_with("pg-merchant-back") {
        return Some(MERCHANT_EDGE_OFFSET);
    }
    if service_name.starts_with("pg-checkout-back") {
        return Some(CHECKOUT_EDGE_OFFSET);
    }
    if service_name.starts_with("pg-fake-rails-back") {
        return Some(FAKE_RAILS_OFFSET);
    }
    if service_name.starts_with("pg-backup-daemon") {
        return Some(BACKUP_DAEMON_OFFSET);
    }
    if service_name.starts_with("pg-object-storage-daemon") {
        return Some(OBJECT_STORAGE_OFFSET);
    }
    None
}

/// Listener port of a service: `core_metrics_port + offset`, or `None` when it does not export
/// metrics or the sum leaves the representable port range.
#[must_use]
pub fn metrics_port(base: u16, service_name: &str) -> Option<u16> {
    let offset = metrics_offset(service_name)?;
    base.checked_add(offset).filter(|port| *port != 0)
}

/// `METRICS_BIND` value (`127.0.0.1:<port>`) for a service, independent of deployment state.
#[must_use]
pub fn metrics_bind(base: u16, service_name: &str) -> Option<String> {
    metrics_port(base, service_name).map(|port| format!("{METRICS_HOST}:{port}"))
}

/// `METRICS_BIND` value for a planned service when the observability stack is enabled.
///
/// This is the single entry point `pgctl` uses for the systemd unit and the service environment
/// files. `impl = ts` services are filtered by the caller (they have no `/metrics` endpoint); the
/// name map already excludes them from the plan.
#[must_use]
pub fn metrics_bind_for(config: &PgctlConfig, service_name: &str) -> Option<String> {
    if !prometheus_enabled(config) {
        return None;
    }
    metrics_bind(
        config.observability.prometheus.core_metrics_port,
        service_name,
    )
}

/// The same environment line the systemd renderer writes (`METRICS_BIND=127.0.0.1:<port>`).
#[must_use]
pub fn metrics_env_line(bind: &str) -> String {
    format!("{METRICS_BIND_ENV}={bind}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Prometheus};

    fn config(enabled: bool, base: u16) -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.observability.enabled = enabled;
        config.observability.prometheus = Prometheus {
            core_metrics_port: base,
            ..Prometheus::default()
        };
        config
    }

    #[test]
    fn the_default_mapping_is_stable_and_unique_per_host() {
        let base = Prometheus::default().core_metrics_port;
        assert_eq!(base, 9600);
        let services = [
            ("pg-core-back", 9600u16),
            ("pg-core-back-core-1", 9600),
            ("pg-core-sandbox", 9601),
            ("pg-core-sandbox-rs", 9601),
            ("pg-admin-back", 9610),
            ("pg-admin-back-2", 9610),
            ("pg-merchant-back", 9611),
            ("pg-checkout-back", 9612),
            ("pg-fake-rails-back", 9613),
            ("pg-backup-daemon", 9614),
            ("pg-object-storage-daemon", 9615),
        ];
        let mut ports = Vec::new();
        for (name, expected) in services {
            assert!(service_implements_metrics(name), "{name}");
            assert_eq!(metrics_port(base, name), Some(expected), "{name}");
            assert_eq!(
                metrics_bind(base, name),
                Some(format!("127.0.0.1:{expected}")),
                "{name}"
            );
            ports.push(expected);
        }
        ports.sort_unstable();
        ports.dedup();
        assert_eq!(ports.len(), 8, "every tier owns one distinct port");
    }

    #[test]
    fn non_instrumented_services_get_no_listener() {
        for name in [
            "postgresql",
            "pg-postgres-primary",
            "pg-pgbouncer",
            "pg-redis",
            "pg-postgres-replica-db-2",
            "pg-admin-nginx",
            "pg-prometheus",
            "pg-node-exporter",
            "pg-minio",
            "nginx",
        ] {
            assert!(!service_implements_metrics(name), "{name}");
            assert_eq!(metrics_port(9600, name), None, "{name}");
            assert_eq!(metrics_bind(9600, name), None, "{name}");
        }
    }

    #[test]
    fn the_stack_switch_gates_every_listener() {
        assert_eq!(metrics_bind_for(&config(false, 9600), "pg-core-back"), None);
        assert_eq!(
            metrics_bind_for(&config(true, 9600), "pg-core-back"),
            Some("127.0.0.1:9600".to_owned())
        );
        assert_eq!(metrics_bind_for(&config(true, 9600), "pg-minio"), None);
        assert_eq!(
            metrics_bind_for(&config(true, 9700), "pg-core-sandbox"),
            Some("127.0.0.1:9701".to_owned()),
            "an operator-chosen base shifts the whole range"
        );
    }

    #[test]
    fn an_overflowing_base_yields_no_listener_instead_of_wrapping() {
        assert_eq!(metrics_port(u16::MAX, "pg-core-back"), Some(u16::MAX));
        assert_eq!(metrics_port(u16::MAX, "pg-core-sandbox"), None);
        assert_eq!(metrics_port(u16::MAX - 5, "pg-admin-back"), None);
        assert_eq!(
            metrics_port(u16::MAX - 20, "pg-admin-back"),
            Some(u16::MAX - 10)
        );
        // Base 0 would land on port 10 for the admin edge; the live core would be port 0, which
        // is not a listener: it is refused rather than rendered.
        assert_eq!(metrics_port(0, "pg-core-back"), None);
    }

    #[test]
    fn the_env_line_is_exact() {
        assert_eq!(
            metrics_env_line("127.0.0.1:9600"),
            "METRICS_BIND=127.0.0.1:9600"
        );
        assert_eq!(METRICS_BIND_ENV, "METRICS_BIND");
    }
}
