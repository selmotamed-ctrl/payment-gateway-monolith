---
id: deploy.firewall
title: Firewall Policy and Application
status: implemented
confidence: high
last_verified: 2026-12-30
verified_against: firewall-lockout-guard-2026-12-30
code:
  - backend-rs/crates/pg-deploy-plan/src/firewall.rs
  - backend-rs/bins/pgctl/src/commands_firewall.rs
  - backend-rs/bins/pgctl/src/ssh/mod.rs
  - backend-rs/bins/pgctl/src/ssh/russh_client.rs
  - backend-rs/bins/pgctl/src/provision_exec.rs
  - backend-rs/bins/pgctl/src/cli.rs
  - backend-rs/crates/pg-deploy-config/src/validate.rs
design_sources:
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#5-host-aware-ufw-firewall--network-isolation-provisioning
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#6-ordered-14-step-multi-host-deployment-pipeline
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#23-reverse-proxy-nginx--caddy-topology
tests:
  - backend-rs/crates/pg-deploy-plan/src/firewall.rs
  - backend-rs/bins/pgctl/src/commands_firewall.rs
  - backend-rs/bins/pgctl/src/ssh/mod.rs
  - backend-rs/bins/pgctl/src/ssh/russh_client.rs
  - backend-rs/crates/pg-deploy-plan/tests/**
gaps:
  - "Every rule is TCP; there is no UDP service policy (only ICMPv4/ICMPv6 are admitted)."
  - "The public 80 rule is hardcoded; a merchant/checkout `http_port` other than 80 is opened by the renderer as 80 instead of the configured port."
  - "`firewall apply` needs an enrolled host key and sudo; the 60 s auto-revert protects against lock-out but there is no CI test against a real nftables host."
  - "The ruleset is replaced wholesale; a foreign table or rule outside `table inet pgctl` is left untouched rather than reconciled."
  - "The Redis storage plan still emits a best-effort `ufw allow` beside the nftables rule (legacy); the two layers are not reconciled."
  - "LAN allowlists are trusted as written; an over-broad `lan_allowlist` widens SSH and admin. Fake Rails tester-portal access is now scoped to configured `services.fake_rails.allowed_cidrs` (not silently the LAN allowlist); production validation restricts those CIDRs to narrow ranges."
---

# Firewall Policy and Application

## 1. Purpose and scope

This part owns the host-aware firewall: the abstract rule model derived from the plan, the nftables ruleset renderer, the merge behaviour for co-located roles, the apply path with its lock-out guard and the verification.

It does not own the host plan (`deploy.planner`), the Nginx `allow`/`deny` layer or the service bind addresses, although all three share `[network].lan_allowlist` and the same private addresses.

The old deploy-wide UFW path (`deploy/lib/firewallConfigurator.ts`, `ufw --force enable`, OS-aware install) is removed. The Rust engine writes one `table inet pgctl` and loads it atomically with `nft -f`. One legacy remnant remains: the Redis storage plan still emits a best-effort `ufw allow` for its sources, in addition to the nftables rule.

## 2. Design intent (extracted and synthesized from ./design)

Every host gets a default-deny inbound policy. Only role-specific ports are opened, and private services are restricted to the private addresses that need them:

- database only from core, backup and peers;
- core only from the three edge tiers (both Live and mandatory Sandbox core listeners, including a dedicated Sandbox host that carries no `core` role);
- admin only from the LAN allowlist, with its backend reachable only from local Nginx;
- merchant/checkout public ports open, backends loopback-only;
- Redis from core, edges (shared rate limiting) and backup;
- audit/log only from core and backup;
- the backup daemon only from core/edges (and database hosts for WAL ingest over the same listener);
- object storage only from core and backup.

If several roles share a host, the rules are the union. The SSH rule is always present before anything is enforced, and the apply path schedules a 60 s revert so a mistake cannot lock the operator out.

## 3. As-built architecture

### 3.1 Base ruleset

`render_ruleset` emits, per host:

```text
# pgctl-managed by pgctl, do not edit
table inet pgctl {
  chain input {
    type filter hook input priority filter; policy drop;
    iif "lo" accept
    ct state established,related accept
    ip protocol icmp accept
    ip6 nexthdr ipv6-icmp accept
    <role rules>
  }
  chain forward { type filter hook forward priority filter; policy drop; }
  chain output  { type filter hook output  priority filter; policy accept; }
}
```

Every rule carries the `pgctl-managed` comment. `verify` uses that marker to prove the live table is ours, and `parse_rule_ports` extracts every `tcp|udp dport` for comparison. The table name `pgctl` is fixed; a stale table from another tool is not touched.

### 3.2 Rule model and merging

`FirewallRule { port, proto: Tcp|Udp, from: Vec<Cidr>, comment }`. `from` empty means any source (a deliberate public vhost); otherwise one `ip saddr { ... }` and/or `ip6 saddr { ... }` line per family.

`normalize()` merges rules by `(port, proto)`:

- if either side is unrestricted, the merged rule is unrestricted;
- otherwise the CIDR lists are unioned, sorted and de-duplicated;
- comments are concatenated with `; `.

The merge is per host, so one public role can widen a shared port for every role on that host. Port collisions across families are rejected by configuration validation before the plan is built.

### 3.3 Role matrix

`plan_firewall` renders one `FirewallPlan` per host:

| Role | Opened ports | Sources |
| :--- | :--- | :--- |
| `core` | core port (planned `pg-core-back`), Sandbox core port (planned `pg-core-sandbox`, always mandatory) | every admin/merchant/checkout private address; a separate Sandbox host gets its own rule |
| `admin` | backend port; Nginx LAN port | backend: loopback only; Nginx: `lan_allowlist` |
| `merchant` | backend port; public 80 and HTTPS port when `public_host` is set | backend: loopback; public: any (warning) |
| `checkout` | backend port; public 80 and HTTPS port when `public_host` is set | backend: loopback; public: any (warning) |
| `fake-rails` | backend port; tester portal port; internal `/control` port (if remote cores) | backend: loopback; portal: configured `services.fake_rails.allowed_cidrs`; `/control`: remote core-plane hosts only |
| `db`, `pg-primary`, `pg-replica` | PostgreSQL port | core, backup, other replicas and loopback |
| `pgbouncer` | PgBouncer port | core |
| `redis` | Redis port | core, edges and backup |
| `audit-db`, `log-db` | PostgreSQL port | core and backup |
| `backup` | daemon port | core and edge hosts |
| `object-storage` | vault port | core and backup |

SSH (the host's `ssh_port`) is part of the rendered ruleset before it is loaded and is restricted to `[network].lan_allowlist`; an empty allowlist produces a warning and an unrestricted SSH rule (the engine refuses to guess). Merchant/checkout public ports produce a warning naming the host because they are intentionally open to the world.

Hosts with no role still get the base ruleset and the SSH rule; `plan_firewall` never returns an empty plan for a configured host.

### 3.4 Apply with a lock-out guard

`pgctl firewall apply --file pgctl.toml [--execute]`:

1. Renders every host's complete ruleset (pure). Without `--execute` it prints the per-host rule counts and warnings and makes no connection.
2. Resolves the host keys from `--known-hosts` (default `~/.config/pgctl/known_hosts`) and the sudo password from the `--sudo-password-env` variable (default `PGCTL_SUDO_PASSWORD`; never argv).
3. Requires `nft` on the host; a missing binary fails closed before anything is changed.
4. On remote SSH connections, reads OpenSSH's unprivileged `$SSH_CONNECTION` and refuses before modifying `/etc/pgctl` or `nftables` if the detected client IP and destination port are not admitted by the rendered ruleset (catching stale `SSH_ALLOWED_CIDRS` / `network.ssh_allowlist` or a wrong `hosts[].ssh_port`).
5. Writes the ruleset under `/etc/pgctl`, stops/resets any stale `pgctl-firewall-revert` unit, schedules the transient `pgctl-firewall-revert` unit (60 s) that restores the previous table or deletes `table inet pgctl`, then loads the new table with `nft -f`.
6. On remote hosts, opens a **brand-new**, strictly pinned SSH connection (`RemoteRunner::connect_once`, 10 s connect timeout, no transient retry backoff sleeps) instead of reusing the established session (`ct state established,related accept` previously allowed a lock-out ruleset to pass verification). That fresh session verifies the live table, cancels `pgctl-firewall-revert`, and re-verifies the live table in case the timer raced with cancellation.
7. If loading or fresh verification fails, `pgctl` attempts an immediate revert over the original session; it cancels the revert timer only if that revert succeeds, leaving the 60 s timer armed otherwise.

`--execute` is refused when a host has no pinned key, and every host is processed under a per-host lock so two operators cannot apply at once. `pgctl firewall verify` re-reads `nft list table inet pgctl` and fails (exit 1) when a planned port is missing, an extra managed port is present or the marker is absent.

### 3.5 Relationship to Nginx and mTLS

The firewall is the outer ring only:

- Nginx adds its own `allow`/`deny` for the admin LAN vhost and the Fake Rails tester portal from configured `lan_allowlist`/`allowed_cidrs`; the planner opens the internal-TLS `/control/` port only to remote core-plane hosts (including a dedicated Sandbox host);
- mTLS and the core's authority checks are independent inner controls;
- the backend ports (4101/4102/4103, core 4000, Fake Rails 4104) bind the private address or loopback and are never publicly reachable through the firewall, even when Nginx fronts them.

## 4. Contracts and invariants

- Default-deny inbound and forward, allow output.
- Loopback, established/related and ICMP essentials are always admitted.
- SSH is always present before the table is loaded; an empty management allowlist is a loud warning, not a silent lock-out.
- Private services are source-restricted to the private addresses that need them.
- Backend ports are reachable only from local Nginx (loopback), never from the LAN.
- An unrestricted rule wins over a restricted one for the same port on a co-located host.
- The ruleset is replaced atomically and reverts after 60 s unless verified.
- `firewall apply` never changes a host without `--execute`.
- No secret (sudo password) appears in argv or output.

## 5. Data / API / config / deployment surface

### Commands

| Command | Effect |
| :--- | :--- |
| `pgctl firewall plan --file <toml> [--out <file>] [--json]` | Render every host's ruleset; no connection. |
| `pgctl firewall apply --file <toml> [--execute] [--known-hosts] [--state-dir] [--sudo-password-env] [--timeout-seconds]` | Dry-run by default; `--execute` loads with the 60 s revert guard. |
| `pgctl firewall verify --file <toml>` | Re-read the live table and compare ports/marker; exit 1 on drift. |

### Inputs

| Key | Meaning |
| :--- | :--- |
| `[network].lan_allowlist` | SSH and admin Nginx sources (Fake Rails tester portal uses its own `allowed_cidrs`). |
| `[[hosts]].private_ip` / `ssh_port` | Sources and the SSH rule. |
| `services.core.port` / `sandbox_port` | Core listeners. |
| `services.edges.*.port` / `.nginx_port` / `.public_host` | Edge backends and public vhosts. |
| `services.fake_rails.port` / `nginx_port` | Fake Rails listeners. |
| `database.port` / `pgbouncer_port` | PostgreSQL and pooler. |
| `redis.port`, `services.backup.port`, `services.object_storage.port` | Storage/daemon listeners. |
| `[sandbox].enabled` | Mandatory true; Sandbox core rule is always emitted. |

### Generated artifacts

- `FirewallPlan` per host (`host`, `address`, `rules`, `ruleset`, `warnings`).
- `/etc/pgctl/firewall.nft`, `/etc/pgctl/firewall.previous.nft` and `/etc/pgctl/firewall-revert.sh` on the target host.
- `pgctl-firewall-revert` transient unit on the target host.

## 6. Operational usage

```bash
# Inspect, then apply one host set
pgctl firewall plan --file pgctl.toml
sudo -E env PGCTL_SUDO_PASSWORD=... pgctl firewall apply --file pgctl.toml --execute

# Prove the live table matches the rendered one
pgctl firewall verify --file pgctl.toml

# Inspect a host directly
ssh <host> 'sudo nft list table inet pgctl'
```

If a host becomes unreachable after an apply, wait 60 s: the revert unit restores the previous table. Use the provider console if the host is still unreachable; a wrong `ssh_port`, an external security group or a missing route can still block access regardless of the ruleset.

## 7. Status and deviations

### Implemented

- Default-deny inbound/forward with loopback, established and ICMP essentials.
- Per-role source restrictions for compute, storage and daemons.
- Co-located union with unrestricted-rule precedence.
- SSH coverage before the table is loaded and an empty-allowlist warning.
- Atomic `nft -f` apply with a 60 s auto-revert and post-apply verification.
- Deterministic rendering and a machine-readable plan.
- Marker-based drift detection.

### Partial

- Only TCP service rules; UDP is not modelled.
- The public HTTP port is hardcoded to 80 rather than `http_port`.
- Live apply/verify is covered by unit tests and local runs, not CI.

### Missing / deferred

- Automatic removal of rules outside `table inet pgctl`.
- A per-host firewall diff/rollback beyond the 60 s guard.
- Provider-level security-group reconciliation.

### Known risks

- A broad rule from one co-located role widens the same port for every role on that host.
- An over-broad `lan_allowlist` opens SSH, admin and Fake Rails together.
- A host whose SSH port is not the one in `[[hosts]]` can still be locked out although the ruleset contains an SSH rule.
- `apply` without `verify` leaves the timer to expire; an operator who disconnects immediately gets the old table back.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pg-deploy-plan firewall
cargo test -p pgctl --lib firewall
```

Covered: base ruleset on every host, SSH allowlist restriction and the empty-allowlist warning, per-role sources, public vhost openness and warnings, deterministic de-duplication (`db`+`pg-primary` on one host produces one 5432 rule), and `parse_rule_ports` round-tripping a listing. Not covered: a real nftables apply, rule persistence across reboot, or provider firewalls.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` sections 5-6.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.3.
- Current firewall behaviour is documented in this part; the historical Rust port deploy plan documents were removed in the 2026-12-23 R8 cleanup.

### Code paths

- `backend-rs/crates/pg-deploy-plan/src/firewall.rs`: rule model, renderer, merge, parser.
- `backend-rs/bins/pgctl/src/commands_firewall.rs`: plan/apply/verify, revert unit.
- `backend-rs/bins/pgctl/src/provision_exec.rs`: SSH, sudo, host lock.
- `backend-rs/crates/pg-deploy-config/src/validate.rs`: collision and CIDR rules.

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust nftables engine (`pgctl firewall`); UFW and the OS-aware installer are retired.
- 2026-12-03: an admin portal with `services.edges.admin.expose_public` opens `nginx_port` (and 80 for the redirect/ACME listener) to any source and reports a warning; otherwise it stays restricted to the LAN allowlist.

- 2026-12-17 — Firewall planner handles mandatory Sandbox core (including a separate host without the core role), scopes the Fake Rails tester portal to configured Fake Rails CIDRs and `/control` to remote core-plane hosts.
- 2026-12-19 (round-4 remediation): a loopback SSH target with a non-22 forwarded management port (QEMU socket lab) also allows guest port 22 from the configured SSH management allowlist, so the in-guest sshd remains reachable after the firewall stage.
- 2026-12-30: Fixed the firewall lock-out guard (`commands_firewall.rs`, `ssh/mod.rs`, `ssh/russh_client.rs`): remote applies now pre-check `$SSH_CONNECTION` (client IP + destination port) before changing the host, reset any failed `pgctl-firewall-revert` unit before arming the 60 s timer, verify and cancel the timer only over a brand-new single-attempt strictly pinned SSH connection (`connect_once`, 10 s timeout, no retry sleeps) with a post-cancel re-check, and keep the 60 s timer armed if immediate rollback fails.
