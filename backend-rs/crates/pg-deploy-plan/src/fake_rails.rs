//! Fake Rails control-plane topology helpers.
//!
//! The emulator's service listener stays on loopback. A core on another host reaches the control
//! API through the dedicated Nginx vhost rendered by [`crate::nginx`]: internal TLS, client
//! certificate required, `/control/` proxied to the loopback listener. These helpers keep the port
//! and the "is a core remote?" decision identical in the config validator, the Nginx plan, the
//! service environment and the credential list.
//!
//! The co-located path is unchanged: loopback plain HTTP, no client certificate, no extra vhost.

#![forbid(unsafe_code)]

use pg_deploy_config::{PgctlConfig, Role};

/// The control proxy listens one port above the tester-portal vhost (`8444` → `8445`).
pub const CONTROL_PORT_OFFSET: u16 = 1;

/// Port of the internal-TLS `/control/` proxy on every Fake Rails host.
#[must_use]
pub fn control_port(config: &PgctlConfig) -> u16 {
    config
        .services
        .fake_rails
        .nginx_port
        .saturating_add(CONTROL_PORT_OFFSET)
}

/// Host names that carry a Fake Rails replica. Mirrors the planner fallback: a document with no
/// explicit `fake-rails` role places the mandatory service on the first core host (or first host).
fn fake_rails_host_names(config: &PgctlConfig) -> Vec<String> {
    let mut names: Vec<String> = config
        .hosts
        .iter()
        .filter(|host| host.has_role(Role::FakeRails))
        .map(|host| host.name.clone())
        .collect();
    if names.is_empty() {
        if let Some(fallback) = config.first_core_host().or_else(|| config.hosts.first()) {
            names.push(fallback.name.clone());
        }
    }
    names
}

/// True when at least one Fake Rails host is not also a core host.
///
/// This is the "remote topology" test used for certificate delivery. A co-located-only deployment
/// keeps the loopback plain-HTTP path and receives no extra client leaf.
#[must_use]
pub fn remote_topology(config: &PgctlConfig) -> bool {
    let core_plane = config.core_plane_host_names();
    fake_rails_host_names(config)
        .iter()
        .any(|rails| core_plane.iter().any(|core| core != rails))
}

/// True when a core planned on `core_host` must use the internal-TLS control proxy.
///
/// The Sandbox core may live on a dedicated host without the `core` role; `core_host` is the
/// planned service host name, so the check is symmetric and does not rely on roles.
#[must_use]
pub fn remote_control_for_host(config: &PgctlConfig, core_host: &str) -> bool {
    fake_rails_host_names(config)
        .iter()
        .any(|rails| rails != core_host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::Host;

    fn host(name: &str, role: Role) -> Host {
        Host {
            name: name.to_owned(),
            address: format!("10.0.0.{}", name.len()),
            private_ip: format!("10.0.0.{}", name.len()),
            roles: vec![role],
            ..Host::default()
        }
    }

    #[test]
    fn the_control_port_is_one_above_the_tester_vhost() {
        let mut config = PgctlConfig::default();
        config.services.fake_rails.nginx_port = 8444;
        assert_eq!(control_port(&config), 8445);
    }

    #[test]
    fn a_colocated_core_keeps_the_loopback_path() {
        let mut config = PgctlConfig::default();
        config.services.fake_rails.enabled = true;
        config.hosts.push(Host {
            roles: vec![Role::Core, Role::FakeRails],
            ..host("app-1", Role::Core)
        });
        assert!(!remote_topology(&config));
        assert!(!remote_control_for_host(&config, "app-1"));
    }

    #[test]
    fn a_separate_fake_rails_host_is_remote_for_every_core() {
        let mut config = PgctlConfig::default();
        config.services.fake_rails.enabled = true;
        config.hosts.push(host("app-1", Role::Core));
        config.hosts.push(host("rails-1", Role::FakeRails));
        assert!(remote_topology(&config));
        assert!(remote_control_for_host(&config, "app-1"));
    }

    #[test]
    fn a_roleless_fallback_fake_rails_on_the_live_host_is_remote_for_the_dedicated_sandbox() {
        let mut config = PgctlConfig::default();
        config.hosts.push(host("core-1", Role::Core));
        config.hosts.push(Host {
            name: "sbx-1".to_owned(),
            address: "10.0.0.70".to_owned(),
            private_ip: "10.0.0.70".to_owned(),
            roles: Vec::new(),
            ..Host::default()
        });
        config.sandbox.host = Some("sbx-1".to_owned());
        // No `fake-rails` role: planner fallback puts it on the first core host.
        assert!(remote_topology(&config));
        assert!(remote_control_for_host(&config, "sbx-1"));
        assert!(!remote_control_for_host(&config, "core-1"));
    }

    #[test]
    fn a_dedicated_sandbox_host_without_the_core_role_is_a_core_plane_host() {
        let mut config = PgctlConfig::default();
        config.services.fake_rails.enabled = true;
        config.hosts.push(host("app-1", Role::Core));
        config.hosts.push(Host {
            name: "sbx-1".to_owned(),
            address: "10.0.0.70".to_owned(),
            private_ip: "10.0.0.70".to_owned(),
            roles: vec![Role::Admin], // no `core` role: dedicated sandbox host
            ..Host::default()
        });
        config.sandbox.host = Some("sbx-1".to_owned());
        config.hosts.push(host("rails-1", Role::FakeRails));
        assert!(remote_control_for_host(&config, "sbx-1"));
        assert!(remote_topology(&config));
        assert!(config.core_plane_host_names().contains(&"sbx-1".to_owned()));
    }
}
