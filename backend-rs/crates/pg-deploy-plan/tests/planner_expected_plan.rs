//! Expected-plan fixture for the Rust planner.
//!
//! The fixture pair in `tests/fixtures/expected_plan/` is a committed example `deploy.env` and the
//! expected executable projection of it. This test imports the same `deploy.env` through
//! `pg_deploy_config::import_env` and compares the **executable projection**: which compute
//! services exist, on which listener, on which SSH host, plus the database identity and the
//! backup daemon. Anything outside that projection (PM2 env, nginx sites, firewall) is covered by
//! its own unit tests, because `pgctl` renders it from the plan.
//!
//! A failure here means a deploy would put a service on the wrong host or port.

use std::collections::BTreeMap;

use pg_deploy_config::{import_env_detailed, parse_env_source, PgctlConfig};
use pg_deploy_plan::{plan, Plan};

const ENV: &str = include_str!("fixtures/expected_plan/example.env");
const EXPECTED_PLAN: &str = include_str!("fixtures/expected_plan/example.plan.json");

/// `(port, ssh host)` of one planned compute service.
type ServiceTable = BTreeMap<String, (u16, String)>;

fn import() -> PgctlConfig {
    let outcome = import_env_detailed(&parse_env_source(ENV));
    for problem in &outcome.problems {
        assert!(
            !problem.is_error(),
            "the expected-plan fixture must import without blocking findings: {problem}"
        );
    }
    outcome.config
}

/// Role of a planned service, from its name (the planner's naming contract).
fn compute_role(name: &str) -> Option<&'static str> {
    if name.ends_with("-nginx") || name.ends_with("-rs") {
        return None;
    }
    if name.starts_with("pg-core-back") || name.starts_with("pg-core-sandbox") {
        return Some("core");
    }
    if name.starts_with("pg-admin-back") {
        return Some("admin");
    }
    if name.starts_with("pg-merchant-back") {
        return Some("merchant");
    }
    if name.starts_with("pg-checkout-back") {
        return Some("checkout");
    }
    if name.starts_with("pg-fake-rails-back") {
        return Some("fake-rails");
    }
    None
}

fn planned_services(desired: &Plan) -> ServiceTable {
    let mut table = ServiceTable::new();
    for service in &desired.services {
        if compute_role(&service.name).is_none() {
            continue;
        }
        let address = desired
            .host(&service.host)
            .map(|host| host.address.clone())
            .unwrap_or_default();
        assert!(
            table
                .insert(service.name.clone(), (service.port, address))
                .is_none(),
            "duplicate service {}",
            service.name
        );
    }
    table
}

fn expected_services() -> (ServiceTable, serde_json::Value) {
    let document: serde_json::Value =
        serde_json::from_str(EXPECTED_PLAN).expect("the committed expected plan is valid JSON");
    assert_eq!(
        document["generator"], "pg-deploy-plan expected_plan fixture (Rust-owned)",
        "the fixture must carry the Rust-owned generator marker"
    );
    let mut table = ServiceTable::new();
    let services = document["services"]
        .as_array()
        .expect("the fixture lists services");
    for service in services {
        let name = service["name"].as_str().expect("name").to_owned();
        let port = u16::try_from(service["port"].as_u64().expect("port")).expect("u16 port");
        let host = service["sshHost"].as_str().expect("sshHost").to_owned();
        assert!(
            table.insert(name.clone(), (port, host)).is_none(),
            "duplicate expected service {name}"
        );
    }
    (table, document)
}

#[test]
fn imported_example_env_projects_the_expected_services() {
    let config = import();
    let desired = plan(&config);
    let ours = planned_services(&desired);
    let (expected, _) = expected_services();

    assert_eq!(
        ours, expected,
        "the planner disagrees with the expected compute service table"
    );
    // The fixture is meaningful: every compute tier is represented.
    for required in [
        "pg-core-back",
        "pg-core-sandbox",
        "pg-admin-back",
        "pg-merchant-back",
        "pg-checkout-back",
        "pg-fake-rails-back",
    ] {
        assert!(ours.contains_key(required), "missing {required}");
    }
}

#[test]
fn plan_matches_the_expected_hosts_and_ports() {
    let config = import();
    let desired = plan(&config);
    let (expected, document) = expected_services();

    assert_eq!(
        planned_services(&desired),
        expected,
        "the planner disagrees on expected service hosts or ports"
    );

    let database = &document["database"];
    assert_eq!(
        config.database.name,
        database["name"].as_str().unwrap_or_default()
    );
    assert_eq!(
        config.database.owner_role,
        database["user"].as_str().unwrap_or_default()
    );
    assert_eq!(
        config.database.port,
        u16::try_from(database["port"].as_u64().unwrap_or(0)).unwrap_or(0)
    );
    assert_eq!(
        config.database.host.as_deref(),
        database["host"].as_str(),
        "the planner must reach the primary on the expected host"
    );

    // `DB_SSH_HOST` and `PG_PRIMARY_NODE` name the same machine (10.0.0.21:22): the planner groups
    // targets by SSH endpoint, so it must not invent a second host for the database role.
    let at_primary = desired
        .hosts
        .iter()
        .filter(|host| host.address == "10.0.0.21" && host.ssh_port == 22)
        .count();
    assert_eq!(at_primary, 1, "{:?}", desired.hosts);
    let primary = desired
        .hosts
        .iter()
        .find(|host| host.address == "10.0.0.21")
        .expect("primary");
    assert!(primary.roles.contains(&pg_deploy_config::Role::PgPrimary));
    assert!(primary.roles.contains(&pg_deploy_config::Role::Db));
}

#[test]
fn backup_targets_match_the_expected_plan() {
    let config = import();
    let (_, document) = expected_services();
    let backup = &document["backup"];
    assert_eq!(
        config.services.backup.enabled,
        backup["enabled"].as_bool().unwrap_or(false)
    );
    assert_eq!(
        config.services.backup.port,
        u16::try_from(backup["daemonPort"].as_u64().unwrap_or(0)).unwrap_or(0)
    );
}
