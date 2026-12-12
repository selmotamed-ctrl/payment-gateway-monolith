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

/// True when at least one Fake Rails host is not also a core host.
///
/// This is the "remote topology" test used for certificate delivery. A co-located-only deployment
/// keeps the loopback plain-HTTP path and receives no extra client leaf.
#[must_use]
pub fn remote_topology(config: &PgctlConfig) -> bool {
    if !config.services.fake_rails.enabled {
        return false;
    }
    config.hosts.iter().any(|rails| {
        rails.has_role(Role::FakeRails)
            && config
                .hosts
                .iter()
                .any(|core| core.has_role(Role::Core) && core.name != rails.name)
    })
}

/// True when a core planned on `core_host` must use the internal-TLS control proxy.
#[must_use]
pub fn remote_control_for_host(config: &PgctlConfig, core_host: &str) -> bool {
    config.services.fake_rails.enabled
        && config
            .hosts
            .iter()
            .any(|rails| rails.has_role(Role::FakeRails) && rails.name != core_host)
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
}
