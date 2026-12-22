//! nftables ruleset rendering (D4-T03, S-SEC-17).
//!
//! The ruleset is rendered per host from the plan (chapter 7 §14): default drop inbound, allow
//! loopback, established/related, ICMP essentials, SSH from the management allowlist, and the
//! per-role service ports from the private addresses that legitimately reach them. Every rule
//! carries a `pgctl-managed` comment so verification can tell our table from a stale one.
//!
//! Pure data: `pgctl firewall plan` prints it, `pgctl firewall apply` loads it atomically
//! (`nft -f` of a complete table) with a 60 s auto-revert timer, then verifies it.

#![forbid(unsafe_code)]

use serde::Serialize;

use pg_deploy_config::{PgctlConfig, Role};

use crate::plan::{plan, Plan};

/// Table name owned by pgctl.
pub const FIREWALL_TABLE: &str = "pgctl";

/// Marker every rule comment carries, so `verify` can prove the table is ours.
pub const MANAGED_MARKER: &str = "pgctl-managed";

/// Transport protocol of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Proto {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
}

impl Proto {
    /// nft keyword.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

/// One allowed inbound port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirewallRule {
    /// Listener port.
    pub port: u16,
    /// Protocol.
    pub proto: Proto,
    /// Source CIDRs; empty means any source (a deliberate public vhost).
    pub from: Vec<String>,
    /// Why the rule exists.
    pub comment: String,
}

/// One host's ruleset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirewallPlan {
    /// Node id.
    pub host: String,
    /// SSH address (for the apply step).
    pub address: String,
    /// Ordered rules (SSH first).
    pub rules: Vec<FirewallRule>,
    /// Rendered `nft` script.
    pub ruleset: String,
    /// Non-blocking notes (unrestricted SSH, public port, ...).
    pub warnings: Vec<String>,
}

/// Render the firewall plan of every host in the document.
#[must_use]
pub fn plan_firewall(config: &PgctlConfig) -> Vec<FirewallPlan> {
    let desired = plan(config);
    let mut plans = Vec::new();
    for host in &desired.hosts {
        let mut warnings = Vec::new();
        let mut rules = Vec::new();

        // SSH: dedicated management allowlist, falling back to `lan_allowlist` for historical
        // documents. An empty allowlist is a warning, not a silent `any`.
        let management_list = if config.network.ssh_allowlist.is_empty() {
            &config.network.lan_allowlist
        } else {
            &config.network.ssh_allowlist
        };
        let management = cidrs(management_list);
        let lan = cidrs(&config.network.lan_allowlist);
        if management.is_empty() {
            warnings.push(format!(
                "{}: network.ssh_allowlist and network.lan_allowlist are empty; SSH is open to any source",
                host.name
            ));
            rules.push(FirewallRule {
                port: host.ssh_port,
                proto: Proto::Tcp,
                from: Vec::new(),
                comment: "ssh (unrestricted: no management allowlist)".to_owned(),
            });
        } else {
            rules.push(FirewallRule {
                port: host.ssh_port,
                proto: Proto::Tcp,
                from: management.clone(),
                comment: "ssh".to_owned(),
            });
        }
        // Loopback SSH targets are tunnel/forward endpoints (for example the QEMU lab host
        // forwards 127.0.0.11:22011 -> guest 10.77.0.11:22). The guest sshd still listens on 22,
        // so permit the forwarded management allowlist to reach guest port 22 as well.
        if host.ssh_port != 22
            && host
                .address
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
        {
            rules.push(FirewallRule {
                port: 22,
                proto: Proto::Tcp,
                from: management.clone(),
                comment: "ssh (forwarded guest port)".to_owned(),
            });
        }

        let mut push = |port: u16, from: Vec<String>, comment: &str| {
            rules.push(FirewallRule {
                port,
                proto: Proto::Tcp,
                from,
                comment: comment.to_owned(),
            });
        };

        // A dedicated Sandbox host may carry no Role::Core; both core planes are allowed to reach
        // storage, the backup daemon and the object vault.
        let core_plane_names = config.core_plane_host_names();
        let core_sources = private_sources_for_host_names(&desired, &core_plane_names);
        let edge_sources =
            private_sources(&desired, &[Role::Admin, Role::Merchant, Role::Checkout]);
        let backup_sources = private_sources(&desired, &[Role::Backup]);
        let replica_sources = private_sources(&desired, &[Role::PgReplica]);
        let local = vec!["127.0.0.1/32".to_owned(), "::1/128".to_owned()];

        // The Sandbox core is mandatory. Push its listener on whichever host plans it, including
        // a dedicated Sandbox host without Role::Core.
        if let Some(sandbox_service) = desired
            .services
            .iter()
            .find(|service| service.name.starts_with("pg-core-sandbox"))
        {
            if sandbox_service.host == host.name {
                push(
                    sandbox_service.port,
                    edge_sources.clone(),
                    "sandbox core from edge hosts",
                );
            }
        }

        for role in &host.roles {
            match role {
                Role::Core => {
                    let port = planned_port_for(&desired, host.name.as_str(), "pg-core-back")
                        .unwrap_or(config.services.core.port);
                    push(port, edge_sources.clone(), "core-back mTLS from edge hosts");
                }
                Role::Admin => {
                    let port = planned_port(&desired, &host.name, "pg-admin-back")
                        .unwrap_or(config.services.edges.admin.port);
                    push(port, local.clone(), "admin-back from local nginx");
                    let admin = &config.services.edges.admin;
                    if admin.is_public() {
                        push(
                            admin.nginx_port,
                            Vec::new(),
                            "PUBLIC admin portal (expose_public)",
                        );
                        if admin.ssl {
                            push(
                                80,
                                Vec::new(),
                                "public HTTP (admin redirect / ACME HTTP-01)",
                            );
                        }
                        warnings.push(format!(
                            "{}: admin portal port {} is open to any source (expose_public)",
                            host.name, admin.nginx_port
                        ));
                    } else {
                        push(
                            admin.nginx_port,
                            lan.clone(),
                            "admin portal from the LAN allowlist",
                        );
                    }
                }
                Role::Merchant => {
                    let port = planned_port(&desired, &host.name, "pg-merchant-back")
                        .unwrap_or(config.services.edges.merchant.port);
                    push(port, local.clone(), "merchant-back from local nginx");
                    public_ports(&mut push, config, Role::Merchant, &mut warnings, &host.name);
                    if let Some(lan_port) = config.services.edges.merchant.lan_port {
                        if lan_port > 0 {
                            push(
                                lan_port,
                                lan.clone(),
                                "merchant LAN portal from LAN allowlist",
                            );
                        }
                    }
                }
                Role::Checkout => {
                    let port = planned_port(&desired, &host.name, "pg-checkout-back")
                        .unwrap_or(config.services.edges.checkout.port);
                    push(port, local.clone(), "checkout-back from local nginx");
                    public_ports(&mut push, config, Role::Checkout, &mut warnings, &host.name);
                    if let Some(lan_port) = config.services.edges.checkout.lan_port {
                        if lan_port > 0 {
                            push(
                                lan_port,
                                lan.clone(),
                                "checkout LAN portal from LAN allowlist",
                            );
                        }
                    }
                }
                Role::FakeRails => {
                    // Handled below from the planned services so a multi-replica or
                    // role-less fallback host still receives every Fake Rails rule.
                }
                Role::Db | Role::PgPrimary | Role::PgReplica => {
                    let port = planned_port(&desired, &host.name, "pg-postgres-primary")
                        .or_else(|| planned_port(&desired, &host.name, "pg-postgres-replica"))
                        .unwrap_or(config.database.port);
                    let mut sources = core_sources.clone();
                    sources.extend(backup_sources.clone());
                    sources.extend(replica_sources.clone());
                    sources.extend(local.clone());
                    push(port, sources, "PostgreSQL from core, backup and replicas");
                }
                Role::Pgbouncer => {
                    push(
                        config.database.pgbouncer_port,
                        core_sources.clone(),
                        "PgBouncer from core hosts",
                    );
                }
                Role::Redis => {
                    let port =
                        planned_port(&desired, &host.name, "pg-redis").unwrap_or(config.redis.port);
                    let mut sources = core_sources.clone();
                    sources.extend(backup_sources.clone());
                    // Public/admin/merchant/checkout edges share Redis rate-limit counters and
                    // auth-revocation reads with core.
                    sources.extend(edge_sources.clone());
                    push(port, sources, "Redis from core, edge and backup hosts");
                }
                Role::AuditDb | Role::LogDb => {
                    let service = if *role == Role::AuditDb {
                        "pg-audit-db"
                    } else {
                        "pg-log-db"
                    };
                    let port =
                        planned_port(&desired, &host.name, service).unwrap_or(config.database.port);
                    let mut sources = core_sources.clone();
                    sources.extend(backup_sources.clone());
                    push(port, sources, "audit/log database from core and backup");
                }
                Role::Backup => {
                    push(
                        config.services.backup.port,
                        [core_sources.clone(), edge_sources.clone()].concat(),
                        "backup daemon control plane",
                    );
                }
                Role::ObjectStorage => {
                    push(
                        config.services.object_storage.port,
                        [core_sources.clone(), backup_sources.clone()].concat(),
                        "object storage daemon (mTLS)",
                    );
                }
            }
        }

        // Mandatory Fake Rails: the backend listener stays loopback; the tester portal and
        // internal-TLS /control proxy are opened on whichever host plans the (possibly
        // multi-replica) service. Discovery by prefix covers `pg-fake-rails-back-<host|n>`.
        let fake_rails_on_host = desired.services.iter().any(|service| {
            service.host == host.name && service.name.starts_with("pg-fake-rails-back")
        });
        if fake_rails_on_host {
            let port = planned_port_for(&desired, &host.name, "pg-fake-rails-back")
                .unwrap_or(config.services.fake_rails.port);
            push(port, local.clone(), "fake-rails-back from local nginx");
        }
        let fake_rails_nginx_on_host = desired.services.iter().any(|service| {
            service.host == host.name && service.name.starts_with("pg-fake-rails-nginx")
        });
        if fake_rails_nginx_on_host {
            // The tester portal/provider API exposure is scoped to the configured Fake Rails
            // allowlist (production validation requires explicit narrow CIDRs), never silently
            // widened to the deployment LAN allowlist.
            let tester_sources = {
                let configured = cidrs(&config.services.fake_rails.allowed_cidrs);
                if configured.is_empty() {
                    vec!["127.0.0.1/32".to_owned(), "::1/128".to_owned()]
                } else {
                    configured
                }
            };
            push(
                config.services.fake_rails.nginx_port,
                tester_sources,
                "fake rails tester portal from the configured Fake Rails allowlist",
            );
            // A remote core-plane host (Live core or a dedicated Sandbox host without the core
            // role) reaches /control through the internal-TLS vhost one port above the portal.
            let mut remote_core_sources = Vec::new();
            for planned in &desired.hosts {
                if planned.name == host.name || !core_plane_names.contains(&planned.name) {
                    continue;
                }
                let address = planned.peer_address();
                if let Some(cidr) = host_cidr(address) {
                    remote_core_sources.push(cidr);
                }
            }
            remote_core_sources.sort();
            remote_core_sources.dedup();
            if !remote_core_sources.is_empty() {
                push(
                    crate::fake_rails::control_port(config),
                    remote_core_sources,
                    "fake rails /control proxy from core-plane hosts",
                );
            }
        }

        if config.observability.enabled {
            let obs = &config.observability;
            let is_monitor = obs
                .host
                .as_deref()
                .is_some_and(|h| h == host.name || h == host.address || h == host.private_ip);
            if is_monitor {
                push(
                    obs.prometheus.port,
                    lan.clone(),
                    "Prometheus UI from LAN allowlist",
                );
                push(
                    obs.alertmanager.port,
                    lan.clone(),
                    "Alertmanager UI from LAN allowlist",
                );
                push(
                    obs.grafana.port,
                    lan.clone(),
                    "Grafana dashboard from LAN allowlist",
                );
            }
            if let Some(mon_host) = obs.host.as_deref().and_then(|mh| {
                desired
                    .hosts
                    .iter()
                    .find(|h| h.name == mh || h.address == mh || h.private_ip == mh)
            }) {
                let mut mon_sources = local.clone();
                if let Some(cidr) = host_cidr(if mon_host.private_ip.is_empty() {
                    &mon_host.address
                } else {
                    &mon_host.private_ip
                }) {
                    mon_sources.push(cidr);
                }
                if obs.node_exporter.enabled {
                    push(
                        obs.node_exporter.port,
                        mon_sources.clone(),
                        "node_exporter from Prometheus",
                    );
                }
                if obs.postgres_exporter.enabled
                    && (host.roles.contains(&Role::PgPrimary) || host.roles.contains(&Role::Db))
                {
                    push(
                        obs.postgres_exporter.port,
                        mon_sources,
                        "postgres_exporter from Prometheus",
                    );
                }
            }
        }

        if !config.is_production() && config.uat_studio.enabled {
            let on_host = config.uat_studio.host.as_deref().map_or(
                host.roles.contains(&Role::Admin) || host.roles.contains(&Role::Core),
                |uh| uh == host.name || uh == host.address || uh == host.private_ip,
            );
            if on_host {
                push(
                    config.uat_studio.nginx_port,
                    lan.clone(),
                    "UAT Studio from LAN allowlist",
                );
            }
        }
        if !config.is_production() && config.mail_sink.enabled && host.roles.contains(&Role::Core) {
            push(
                config.mail_sink.http_port,
                lan.clone(),
                "local mail sink web inbox from LAN allowlist",
            );
        }

        drop(push);
        let rules = normalize(rules);
        let ruleset = render_ruleset(&rules);
        plans.push(FirewallPlan {
            host: host.name.clone(),
            address: host.address.clone(),
            rules,
            ruleset,
            warnings,
        });
    }
    plans.sort_by(|left, right| left.host.cmp(&right.host));
    plans
}

fn public_ports(
    push: &mut impl FnMut(u16, Vec<String>, &str),
    config: &PgctlConfig,
    role: Role,
    warnings: &mut Vec<String>,
    host: &str,
) {
    let edge = match role {
        Role::Merchant => &config.services.edges.merchant,
        Role::Checkout => &config.services.edges.checkout,
        _ => return,
    };
    if edge.public_host.is_some() {
        push(edge.nginx_port, Vec::new(), "public HTTPS vhost");
        push(
            edge.http_port,
            Vec::new(),
            "public HTTP (redirect to HTTPS / ACME HTTP-01)",
        );
        warnings.push(format!(
            "{host}: port {}/{} are open to any source (public vhost)",
            edge.http_port, edge.nginx_port
        ));
    }
}

fn planned_port(desired: &Plan, host: &str, service: &str) -> Option<u16> {
    desired
        .services
        .iter()
        .find(|candidate| candidate.host == host && candidate.name == service)
        .map(|candidate| candidate.port)
}

/// Port of a service planned on `host`, matching the exact base name or its multi-node/replica
/// suffix (`pg-fake-rails-back-1`, `pg-core-back-core-1`).
fn planned_port_for(desired: &Plan, host: &str, base: &str) -> Option<u16> {
    let prefix = format!("{base}-");
    desired
        .services
        .iter()
        .find(|candidate| {
            candidate.host == host
                && (candidate.name == base || candidate.name.starts_with(&prefix))
        })
        .map(|candidate| candidate.port)
}

fn private_sources(desired: &Plan, roles: &[Role]) -> Vec<String> {
    let mut sources = Vec::new();
    for host in &desired.hosts {
        if host.roles.iter().any(|role| roles.contains(role)) {
            let address = if host.private_ip.is_empty() {
                &host.address
            } else {
                &host.private_ip
            };
            if let Some(cidr) = host_cidr(address) {
                sources.push(cidr);
            }
        }
    }
    sources.sort();
    sources.dedup();
    sources
}

fn private_sources_for_host_names(desired: &Plan, names: &[String]) -> Vec<String> {
    let mut sources = Vec::new();
    for host in &desired.hosts {
        if names.iter().any(|name| name == &host.name) {
            let address = if host.private_ip.is_empty() {
                &host.address
            } else {
                &host.private_ip
            };
            if let Some(cidr) = host_cidr(address) {
                sources.push(cidr);
            }
        }
    }
    sources.sort();
    sources.dedup();
    sources
}

/// `/32` for IPv4, `/128` for IPv6; `None` for a hostname (the planner validates literals).
fn host_cidr(address: &str) -> Option<String> {
    if address.parse::<std::net::Ipv4Addr>().is_ok() {
        return Some(format!("{address}/32"));
    }
    if address.parse::<std::net::Ipv6Addr>().is_ok() {
        return Some(format!("{address}/128"));
    }
    None
}

fn cidrs(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = values
        .iter()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn normalize(mut rules: Vec<FirewallRule>) -> Vec<FirewallRule> {
    let mut merged: Vec<FirewallRule> = Vec::new();
    for rule in rules.drain(..) {
        let mut from = rule.from;
        from.sort();
        from.dedup();
        if let Some(existing) = merged
            .iter_mut()
            .find(|candidate| candidate.port == rule.port && candidate.proto == rule.proto)
        {
            if existing.from.is_empty() || from.is_empty() {
                existing.from.clear();
            } else {
                existing.from.extend(from);
                existing.from.sort();
                existing.from.dedup();
            }
            if !existing.comment.contains(rule.comment.as_str()) {
                existing.comment.push_str("; ");
                existing.comment.push_str(&rule.comment);
            }
            continue;
        }
        merged.push(FirewallRule {
            port: rule.port,
            proto: rule.proto,
            from,
            comment: rule.comment,
        });
    }
    merged.sort_by(|left, right| {
        (left.proto, left.port, left.comment.as_str()).cmp(&(
            right.proto,
            right.port,
            right.comment.as_str(),
        ))
    });
    merged
}

/// Render the complete `nft` script for one host.
#[must_use]
pub fn render_ruleset(rules: &[FirewallRule]) -> String {
    let mut text = format!(
        "table inet {FIREWALL_TABLE}\ndelete table inet {FIREWALL_TABLE}\n# {MANAGED_MARKER} by pgctl, do not edit\ntable inet {FIREWALL_TABLE} {{\n  chain input {{\n    type filter hook input priority filter; policy drop;\n    iif \"lo\" accept\n    ip saddr 127.0.0.1 ip daddr 127.0.0.1 accept\n    ip6 saddr ::1 ip6 daddr ::1 accept\n    ct state established,related accept\n    ip protocol icmp accept\n    ip6 nexthdr ipv6-icmp accept\n"
    );
    for rule in rules {
        text.push_str(&render_rule(rule));
    }
    text.push_str(
        "  }\n  chain forward {\n    type filter hook forward priority filter; policy drop;\n  }\n  chain output {\n    type filter hook output priority filter; policy accept;\n  }\n}\n",
    );
    text
}

fn render_rule(rule: &FirewallRule) -> String {
    let mut lines = String::new();
    let comment = format!("{MANAGED_MARKER} {}", rule.comment.replace('"', "'"));
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    for source in &rule.from {
        if source.contains(':') {
            v6.push(source.clone());
        } else {
            v4.push(source.clone());
        }
    }
    let families: [(&str, &Vec<String>); 2] = [("ip", &v4), ("ip6", &v6)];
    for (family, sources) in families {
        // A restricted rule has no source for this family: emitting an unqualified accept line
        // would open the port to every address of that family. Only the restricted family line
        // is rendered; the unrestricted case is handled after the loop.
        if sources.is_empty() {
            continue;
        }
        lines.push_str(&format!(
            "    {} dport {} {family} saddr {{ {} }} accept comment \"{comment}\"\n",
            rule.proto.as_str(),
            rule.port,
            sources.join(", ")
        ));
    }
    if rule.from.is_empty() {
        // One unrestricted line is enough; the v4/v6 pair above would duplicate it.
        return format!(
            "    {} dport {} accept comment \"{comment}\"\n",
            rule.proto.as_str(),
            rule.port
        );
    }
    lines
}

/// Extract every `dport` with its protocol from `nft list` output, for verification.
#[must_use]
pub fn parse_rule_ports(listing: &str) -> Vec<(Proto, u16)> {
    let mut ports = Vec::new();
    for line in listing.lines() {
        let proto = if line.contains("tcp dport") {
            Proto::Tcp
        } else if line.contains("udp dport") {
            Proto::Udp
        } else {
            continue;
        };
        let Some(after) = line.split("dport").nth(1) else {
            continue;
        };
        let number: String = after
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if let Ok(port) = number.parse::<u16>() {
            ports.push((proto, port));
        }
    }
    ports.sort();
    ports.dedup();
    ports
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host};

    fn host(name: &str, roles: &[Role], address: &str, port: Option<u16>) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: roles.to_vec(),
            private_ip: address.to_owned(),
            service_port: port,
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Test);
        config.hosts = vec![
            host(
                "db-1",
                &[Role::PgPrimary, Role::Pgbouncer],
                "10.0.0.21",
                Some(5432),
            ),
            host("core-1", &[Role::Core], "10.0.0.11", Some(4000)),
            host("admin-1", &[Role::Admin], "10.0.0.30", None),
            host("merchant-1", &[Role::Merchant], "203.0.113.10", None),
            host("checkout-1", &[Role::Checkout], "203.0.113.20", None),
        ];
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.pgbouncer = true;
        config.network.lan_allowlist = vec!["10.0.0.0/24".to_owned()];
        config.services.edges.merchant.public_host = Some("merchant.example.ly".to_owned());
        config.services.edges.checkout.public_host = Some("pay.example.ly".to_owned());
        config
    }

    #[test]
    fn ssh_allowlist_is_independent_from_the_lan_allowlist() {
        let mut config = config();
        config.network.ssh_allowlist = vec!["192.0.2.10/32".to_owned()];
        let plan = &plan_firewall(&config)[0];
        assert!(
            plan.ruleset
                .contains("tcp dport 22 ip saddr { 192.0.2.10/32 } accept"),
            "{}",
            plan.ruleset
        );
        assert!(
            plan.ruleset.contains("10.0.0.0/24"),
            "the LAN vhosts must keep using the LAN allowlist: {}",
            plan.ruleset
        );
    }

    #[test]
    fn every_host_gets_a_complete_default_drop_ruleset() {
        let plans = plan_firewall(&config());
        assert_eq!(plans.len(), 5);
        for plan in &plans {
            assert!(plan.ruleset.contains("table inet pgctl {"));
            assert!(
                plan.ruleset
                    .starts_with("table inet pgctl\ndelete table inet pgctl\n"),
                "every apply must replace the old table instead of appending duplicate rules"
            );
            assert!(plan.ruleset.contains("policy drop;"));
            assert!(plan.ruleset.contains("iif \"lo\" accept"));
            assert!(
                plan.ruleset
                    .contains("ip saddr 127.0.0.1 ip daddr 127.0.0.1 accept"),
                "local IPv4 loopback traffic must be allowed explicitly (WSL does not populate iif \"lo\")"
            );
            assert!(
                plan.ruleset.contains("ip6 saddr ::1 ip6 daddr ::1 accept"),
                "local IPv6 loopback traffic must be allowed explicitly"
            );
            assert!(plan.ruleset.contains("ct state established,related accept"));
            assert!(plan.ruleset.contains("ip protocol icmp accept"));
            assert!(plan.ruleset.contains("ip6 nexthdr ipv6-icmp accept"));
            assert!(plan.ruleset.contains(MANAGED_MARKER));
            assert!(plan.ruleset.contains("chain output"));
            assert!(plan.ruleset.ends_with("}\n"));
        }
    }

    #[test]
    fn ssh_is_restricted_to_the_management_allowlist() {
        let plans = plan_firewall(&config());
        for plan in &plans {
            assert!(
                plan.ruleset
                    .contains("tcp dport 22 ip saddr { 10.0.0.0/24 } accept"),
                "{}",
                plan.ruleset
            );
            // An IPv4-only allowlist must not produce an unqualified IPv6 accept line.
            assert!(
                !plan.ruleset.contains("tcp dport 22 accept"),
                "restricted SSH opened on the missing family: {}",
                plan.ruleset
            );
        }
        let mut open = config();
        open.network.lan_allowlist.clear();
        let plan = &plan_firewall(&open)[0];
        assert!(plan
            .warnings
            .iter()
            .any(|warning| warning.contains("SSH is open to any source")));
        assert!(plan.ruleset.contains("tcp dport 22 accept"));
    }

    #[test]
    fn role_ports_only_accept_their_legitimate_sources() {
        let plans = plan_firewall(&config());
        let db = plans.iter().find(|plan| plan.host == "db-1").expect("db");
        // PostgreSQL from the core box and loopback; never from the public merchant IP.
        assert!(db
            .ruleset
            .contains("tcp dport 5432 ip saddr { 10.0.0.11/32, 127.0.0.1/32 }"));
        assert!(!db.ruleset.contains("203.0.113.10"));
        // The PostgreSQL source list is IPv4-only; the missing IPv6 family must not be open.
        assert!(!db.ruleset.contains("tcp dport 5432 accept"));
        let core = plans
            .iter()
            .find(|plan| plan.host == "core-1")
            .expect("core");
        assert!(core.ruleset.contains(
            "tcp dport 4000 ip saddr { 10.0.0.30/32, 203.0.113.10/32, 203.0.113.20/32 }"
        ));
        let admin = plans
            .iter()
            .find(|plan| plan.host == "admin-1")
            .expect("admin");
        assert!(admin
            .ruleset
            .contains("tcp dport 4101 ip saddr { 127.0.0.1/32 }"));
        assert!(admin
            .ruleset
            .contains("tcp dport 8443 ip saddr { 10.0.0.0/24 }"));
    }

    #[test]
    fn remote_fake_rails_control_is_open_only_to_core_hosts() {
        let mut cfg = config();
        cfg.services.fake_rails.enabled = true;
        cfg.hosts
            .push(host("rails-1", &[Role::FakeRails], "10.0.0.60", None));
        let plans = plan_firewall(&cfg);
        let rails = plans
            .iter()
            .find(|plan| plan.host == "rails-1")
            .expect("rails host");
        assert!(
            rails
                .ruleset
                .contains("tcp dport 8445 ip saddr { 10.0.0.11/32 }"),
            "{}",
            rails.ruleset
        );
        assert!(
            !rails.ruleset.contains("tcp dport 8445 accept"),
            "the control proxy must never be open to any source: {}",
            rails.ruleset
        );

        // A co-located-only Fake Rails host needs no control-proxy rule at all.
        let mut local = cfg.clone();
        local.hosts.retain(|host| host.name != "core-1");
        local
            .hosts
            .iter_mut()
            .find(|host| host.name == "rails-1")
            .expect("rails host")
            .roles
            .push(Role::Core);
        let local_plan = plan_firewall(&local);
        let local_rails = local_plan
            .iter()
            .find(|plan| plan.host == "rails-1")
            .expect("local rails host");
        assert!(!local_rails.ruleset.contains("tcp dport 8445"));
    }

    #[test]
    fn a_dedicated_sandbox_host_and_fake_rails_replicas_are_included() {
        let mut cfg = config();
        cfg.services.fake_rails.enabled = true;
        cfg.services.fake_rails.allowed_cidrs = vec!["10.0.0.0/24".to_owned()];
        cfg.sandbox.host = Some("sbx-1".to_owned());
        cfg.hosts.push(host("sbx-1", &[], "10.0.0.70", None));
        cfg.hosts
            .push(host("rails-1", &[Role::FakeRails], "10.0.0.61", None));
        cfg.hosts
            .push(host("rails-2", &[Role::FakeRails], "10.0.0.62", None));

        let desired = plan(&cfg);
        assert_eq!(
            desired.service("pg-core-sandbox").map(|s| s.host.as_str()),
            Some("sbx-1")
        );
        assert!(desired
            .services
            .iter()
            .any(|s| s.name == "pg-fake-rails-back-rails-1"));
        assert!(desired
            .services
            .iter()
            .any(|s| s.name == "pg-fake-rails-back-rails-2"));

        let plans = plan_firewall(&cfg);
        let db = plans.iter().find(|p| p.host == "db-1").expect("db");
        assert!(
            db.ruleset
                .contains("tcp dport 5432 ip saddr { 10.0.0.11/32, 10.0.0.70/32, 127.0.0.1/32 }"),
            "the dedicated Sandbox host must reach PostgreSQL: {}",
            db.ruleset
        );
        let sandbox = plans.iter().find(|p| p.host == "sbx-1").expect("sbx");
        assert!(
            sandbox.ruleset.contains(
                "tcp dport 4005 ip saddr { 10.0.0.30/32, 203.0.113.10/32, 203.0.113.20/32 }"
            ),
            "the dedicated Sandbox host must accept edges on its listener: {}",
            sandbox.ruleset
        );
        for rails_name in ["rails-1", "rails-2"] {
            let rails = plans
                .iter()
                .find(|p| p.host == rails_name)
                .unwrap_or_else(|| panic!("{rails_name}"));
            assert!(
                rails
                    .ruleset
                    .contains("tcp dport 8445 ip saddr { 10.0.0.11/32, 10.0.0.70/32 }"),
                "control proxy on {rails_name} must allow both core planes: {}",
                rails.ruleset
            );
            assert!(
                rails
                    .ruleset
                    .contains("tcp dport 8444 ip saddr { 10.0.0.0/24 }"),
                "tester portal on {rails_name} must use the Fake Rails allowlist: {}",
                rails.ruleset
            );
        }
    }

    #[test]
    fn public_vhosts_are_open_and_warned_about() {
        let plans = plan_firewall(&config());
        let merchant = plans
            .iter()
            .find(|plan| plan.host == "merchant-1")
            .expect("merchant");
        assert!(merchant.ruleset.contains("tcp dport 443 accept"));
        assert!(merchant.ruleset.contains("tcp dport 80 accept"));
        assert!(merchant
            .warnings
            .iter()
            .any(|warning| warning.contains("public vhost")));
    }

    #[test]
    fn rendering_is_deterministic_and_rules_are_deduplicated() {
        let first = plan_firewall(&config());
        let second = plan_firewall(&config());
        assert_eq!(first, second);
        // `Db` and `PgPrimary` on one host produce one PostgreSQL rule, not two.
        let db = first.iter().find(|plan| plan.host == "db-1").expect("db");
        let count = db.rules.iter().filter(|rule| rule.port == 5432).count();
        assert_eq!(count, 1, "{:?}", db.rules);
    }

    #[test]
    fn rule_ports_round_trip_through_a_listing() {
        let listing = "\
table inet pgctl {
\tchain input {
\t\ttcp dport 22 ip saddr { 10.0.0.0/24 } accept comment \"pgctl-managed ssh\"
\t\ttcp dport 4000 accept comment \"pgctl-managed core\"
\t\tudp dport 5353 accept comment \"pgctl-managed mdns\"
\t}
}";
        assert_eq!(
            parse_rule_ports(listing),
            vec![(Proto::Tcp, 22), (Proto::Tcp, 4000), (Proto::Udp, 5353)]
        );
    }
}
