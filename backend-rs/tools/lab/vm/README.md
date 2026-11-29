# KVM lab for the Rust/ntex port

Three disposable QEMU/KVM guests on one Linux host, wired as if they were
separate private machines. The harness boots them, verifies SSH/L2/egress,
snapshots them and renders the configuration that the TypeScript test-matrix
runner and `pgctl` consume.

Everything runtime lives under `tools/lab/.state/` and `tools/lab/.cache/`
(0600 where relevant, git-ignored). No VM image, disk, key or secret is
committed.

## Topology

```
                         host (Linux, KVM)
                 socket mode: 127.0.0.11-13 forwards
                 bridge mode: 10.77.0.1/24
                              |
          QEMU multicast L2: 230.0.0.1:1234 (10.77.0.0/24)
          /                   |                    \
  pg-lab-store          pg-lab-core           pg-lab-backup
  10.77.0.11            10.77.0.12            10.77.0.13
  PostgreSQL 18         core-rs + sandbox     backup daemon
  PgBouncer             admin/merchant/       second object-storage
  Redis                 checkout edges        node / vault
  audit + log DBs       Fake Rails
                        object-storage daemon
```

* Default transport is **socket**: `-netdev socket,mcast=230.0.0.1:1234` is
  the isolated L2, and QEMU user-mode `hostfwd` on `127.0.0.11-13` is the only
  host access. No root, no tap, no bridge.
* **Bridge** mode (`sudo ./up.sh --bridge`) creates `pg-lab0` at `10.77.0.1/24`
  and taps. The host reaches every guest directly; online mode adds NAT.

## Prerequisites (Arch host, 16 cores / 31 GiB / ~60 GiB free)

```bash
cd /home/salem/payment-gateway/backend-rs/tools/lab/vm
./install-deps.sh                 # qemu-system-x86, qemu-img, xorriso, ssh, python
ls -l /dev/kvm                    # must exist and be rw for your user
sudo usermod -aG kvm "$USER"      # then log out/in once (install-deps checks this)
```

If `/dev/kvm` is missing: `sudo modprobe kvm_intel` (Intel) or `kvm_amd` (AMD).
The base image is Debian 13 genericcloud; it is downloaded into
`tools/lab/.cache/images` and verified against Debian's published
`SHA512SUMS` before first use.

## Quick start

```bash
cd /home/salem/payment-gateway/backend-rs/tools/lab/vm

./up.sh --smoke          # first boot: egress on for cloud-init, then offline
./status.sh              # table + host budget
./ssh.sh core            # interactive shell as the 'lab' user
./render-configs.sh      # writes .state/config/{lab.socket.json,pgctl.socket.toml}
source .state/config/env.sh

# TypeScript test-matrix (validate/plan/bootstrap are read-only)
(cd ../../../../deploy && bun run test-matrix:validate --config="$LAB_MATRIX_CONFIG")
(cd ../../../../deploy && bun run test-matrix:plan     --config="$LAB_MATRIX_CONFIG")
./matrix.sh bootstrap

# Rust pgctl consumes the generated pgctl.toml
(cd ../../../../backend-rs && cargo run -p pgctl -- config validate --file tools/lab/vm/.state/config/pgctl.socket.toml)

./down.sh                # graceful stop, disks kept
./down.sh --destroy      # delete disks/seeds/keys/secrets/network
```

`pgctl lab` is still a D6 stub in this checkout (`commands.rs` prints
`not_implemented`), so the executable path today is the TypeScript matrix
runner; the lab config is the same JSON schema it validates. Once D6 lands it
reads the rendered `lab.socket.json` / `lab.bridge.json` through `--config`.

## Commands

| Command | Effect |
| :--- | :--- |
| `./up.sh` | Boot/reuse the three VMs. First boot enables egress for cloud-init, then restarts offline. |
| `./up.sh --smoke` | Boot and run the SSH/L2/egress checks. |
| `./up.sh --online` | Boot with egress enabled (or restart a running lab online). |
| `./up.sh --offline` | Boot/restart with egress blocked. |
| `./up.sh --keep-online` | Do not auto-restart offline after a first online boot. |
| `./up.sh --recreate` | Delete the three overlays + seeds first (does not touch the cached image). |
| `./up.sh --destroy` | Alias for `./down.sh --destroy`. |
| `./down.sh [--force]` | ACPI powerdown, QEMU quit, then TERM/KILL if needed. |
| `./down.sh --destroy [--keep-disks]` | Remove disks, seeds, snapshots, keys, secrets, network state (`--keep-disks` keeps the disks, key and secrets). |
| `./status.sh [--json\|--smoke\|--short]` | State, SSH/LAN, cloud-init, RSS, host CPU/RAM/disk budget. |
| `./smoke.sh` | QMP, SSH, static IP, inter-VM ICMP, marker, sudo, egress policy. |
| `./snapshot.sh create [NAME]` | Offline qcow2 internal snapshots of all three disks. |
| `./snapshot.sh list\|restore\|delete\|info` | Manage those snapshots. Requires `./down.sh` first. |
| `./render-configs.sh [--mode socket\|bridge]` | Render runnable lab JSON, pgctl TOML, SSH config, `env.sh`. |
| `./secrets.sh init\|show\|get NAME [--reveal]\|write-pgctl` | Per-lab secrets, 0600, never printed by default; `write-pgctl` emits the `secret:<name>` store for `lab.toml`. |
| `./image.sh fetch\|info\|clean` | Base image cache and checksum. |
| `./net.sh on\|off\|status` | Restart the lab with egress enabled/disabled. |
| `./packages.sh <store\|core\|backup\|all> [--pgdg]` | apt packages while online; `--pgdg` installs PostgreSQL 18/PgBouncer/Redis packages on the store. |
| `./matrix.sh validate\|plan\|bootstrap\|run\|teardown\|schema` | Wrapper for the TS test-matrix. `run` needs `LAB_ALLOW_MATRIX_RUN=1`. |
| `./ssh.sh <store\|core\|backup\|all> [cmd]` | SSH with the generated config. |
| `./hostkeys.sh` | Print each VM's SSH host-key fingerprint and `pgctl hosts enrol` commands. |

## Resource footprint

Default profile, matching the 16-core / 31 GiB / 60 GiB host:

| VM | vCPU | RAM | Disk (qcow2, sparse) | Services |
| :--- | ---: | ---: | ---: | :--- |
| `pg-lab-store` | 4 | 8 GiB | 20 GiB | PostgreSQL 18, PgBouncer, Redis, audit/log DBs |
| `pg-lab-core` | 6 | 8 GiB | 20 GiB | core-rs, sandbox core, 3 edges, Fake Rails, object-storage daemon |
| `pg-lab-backup` | 2 | 4 GiB | 12 GiB | backup daemon, second object-storage node, vault |
| **Total** | **12** | **20 GiB** | **52 GiB virtual** | |

The overlays share one read-only base image (`~0.5-1 GiB` in the cache). Actual
disk use grows with the seed; a COMPACT history normally uses a few GiB per
guest. Leave at least 4 host cores, ~8-10 GiB RAM and ~15 GiB free disk for the
host.

Smaller host: `LAB_PROFILE=small ./up.sh --smoke` gives 2/4/2 vCPU, 4/6/3 GiB
and 12/16/10 GiB (8 vCPU, 13 GiB, 38 GiB virtual). Override individual values,
for example `LAB_STORE_DISK=40G` **before the first boot** (resizing a live
overlay needs `qemu-img resize` plus guest `growpart`).

## Network model

Socket mode (default, no root):

| From host to | Address | Ports |
| :--- | :--- | :--- |
| store SSH | `127.0.0.11:22011` | 22 |
| store services | `127.0.0.11` | 5432 PostgreSQL, 6432 PgBouncer, 6379 Redis |
| core SSH | `127.0.0.12:22012` | 22 |
| core services | `127.0.0.12` | 4000 core, 4005 sandbox, 4101 admin, 4102 merchant, 4103 checkout, 4104 Fake Rails, 4095 object storage, 8081/8082 LAN vhosts, 8443 admin nginx, 8444 Fake Rails nginx |
| backup SSH | `127.0.0.13:22013` | 22 |
| backup services | `127.0.0.13` | 4090 backup daemon, 4095 second object-storage node |

Only those listeners are forwarded; QEMU binds them on loopback addresses, not
`0.0.0.0`. Guest-to-guest traffic uses `10.77.0.0/24` over the multicast L2.
Guests cannot initiate connections to the host. Host-forwarded connections
arrive inside a guest from QEMU's slirp gateway (`10.0.2.2`), so the lab
allowlists include `10.0.2.0/24` in addition to `10.77.0.0/24`; without it the
admin LAN guard would reject matrix gate calls in socket mode.

Bridge mode: guests are `10.77.0.11-13/24`, host `10.77.0.1`, SSH port 22.
`sudo ./up.sh --bridge` creates `pg-lab0` and taps; all ports are directly
reachable from the host (less locked down than socket mode). Online mode adds
`iptables` masquerade and `ip_forward=1`; `./down.sh` removes both.

Egress:

* First boot is deliberately online so cloud-init can install
  `qemu-guest-agent`, `rsync`, `chrony`, `nftables`, `iputils-ping`, etc. After
  cloud-init finishes, `up.sh` automatically restarts the guests with
  `restrict=on` (socket) / no NAT (bridge).
* `./net.sh on` restarts the lab with egress; `./net.sh off` restores offline.
  This is a guest restart (~20-40 s), because QEMU's `restrict` is a boot
  option. `./up.sh --online` / `--offline` do the same directly.
* Offline guests can still use the isolated `10.77.0.0/24` network. There is no
  DNS or NTP reachability while offline; clock drift is expected and harmless
  for the lab.

## Cloud-init and OS

`cloud-init/` contains the NoCloud templates. Per VM, `up.sh` renders:

* user `lab`, key-only SSH (the generated `.state/ssh/id_ed25519`), passwordless
  sudo, `PermitRootLogin no`;
* static `lan0` (`10.77.0.11-13/24`) matched by deterministic MAC, plus
  `wan0` DHCP in socket mode;
* `/etc/pg-lab-matrix` with `lab`, `vm`, `role`, `created` — the teardown
  marker the test-matrix expects; `/etc/hosts` entries for all three names;
* baseline packages and `qemu-guest-agent`.

The cloud image is never modified; each VM boots a qcow2 overlay with the base
image as a read-only backing file. `--recreate` rebuilds an overlay, `--destroy`
removes it, and `image.sh clean` removes the cache only when no overlay needs it.

## Secrets

`.state/secrets.env` is generated once per lab, mode 0600, git-ignored. It holds
the DB owner/app/replication passwords, Redis password, KMS key, backup key,
object-storage KEK, Fake Rails API key and S3 keys. `secrets.sh show` prints
names only; `secrets.sh get NAME --reveal` is the explicit opt-in.
`lab.toml` refers to them as `secret:<name>`; no value is stored in the TOML.
`./secrets.sh write-pgctl` writes `.state/pgctl.secrets.env` (0600) with the
names used by `lab.toml` (`db-owner`, `db-app`, `redis`, ...) for
`pgctl ... --secrets`.

Snapshots include the guest disks, which include any secrets written inside the
guests. Protect `.state/snapshots` accordingly. `--destroy` removes the host
copies; it cannot wipe a snapshot you copied elsewhere.

## Snapshots

```bash
./down.sh
./snapshot.sh create baseline
./up.sh
# ... experiments ...
./down.sh
./snapshot.sh restore baseline
./up.sh
```

Snapshots are qcow2 internal snapshots on all three overlays plus a 0600 JSON
record in `.state/snapshots/`. They require the VMs to be stopped; there is no
live snapshot path. Restore is destructive for the current guest state.

## Integration with the test matrix and pgctl

`render-configs.sh` writes:

* `.state/config/lab.socket.json` — the same schema as
  `deploy/test-matrix/machines.schema.json`; addresses are `127.0.0.11-13`
  with per-VM SSH ports. This is directly usable by
  `bun run test-matrix:* --config=...`.
* `.state/config/lab.bridge.json` — `10.77.0.11-13`, SSH 22.
* `.state/config/pgctl.<mode>.toml` — a `pgctl.toml` with three hosts, managed
  PostgreSQL/PgBouncer/Redis, self-signed TLS, Fake Rails, sandbox, backup and
  object storage. `pgctl config validate` and `pgctl plan` accept it.
* `.state/ssh/config` — host aliases `pg-lab-store/store`, `pg-lab-core/core`,
  `pg-lab-backup/backup`; known hosts pinned in `.state/ssh/known_hosts`.
* `.state/config/env.sh` — exports `LAB_MATRIX_CONFIG`, `LAB_PGCTL_CONFIG`,
  `LAB_SSH_CONFIG`, `LAB_TRANSPORT`.

The static `lab.json`/`lab.toml` are bridge-addressed and safe to inspect; the
rendered files are what the runners should use. `lab.json` uses
`services.objectStore.provision=false` (the harness does not install MinIO);
`matrix.sh bootstrap` therefore skips MinIO and only checks SSH/sudo/peer
keys/marker. The backup engine in `lab.toml` is local-repo `pg-native`, so no
S3 endpoint is required for the first drills.

A real deploy (`pgctl provision --execute`, `matrix.sh run`) needs guest
egress for packages. Run `./net.sh on` first, deploy, then `./net.sh off`.
`./packages.sh store --pgdg` pre-installs PostgreSQL 18/PgBouncer/Redis
packages when you want to avoid a deploy-time download.

`pgctl` pins SSH host keys. After boot, `./hostkeys.sh` prints each VM's
ED25519 fingerprint and the exact `pgctl hosts enrol --file ... --host ...
--fingerprint ...` commands; the TypeScript matrix/deploy engine accepts the
new keys on first use.

## What the smoke mode proves, and what is still manual

Proven by `./up.sh --smoke` / `./status.sh --smoke`:

* all three QEMU processes are alive and QMP answers `running`;
* key-based SSH works as `lab` and the hostname matches;
* `lan0` has the expected `10.77.0.11-13/24` address and every VM can ICMP
  every other VM over the isolated L2;
* passwordless sudo and `/etc/pg-lab-matrix` exist;
* cloud-init is done (or reports an error);
* in socket mode every documented host forward is listening;
* in offline mode no guest can reach `https://deb.debian.org` (and in online
  mode the check is informational);
* in bridge mode the host can ICMP every guest.

Not covered, and intentionally left to the coordinator:

* `pgctl provision --execute` / PostgreSQL 18, PgBouncer, Redis configuration;
* core-rs, sandbox, edges, Fake Rails, object storage and backup daemon
  deployment and health;
* the 12 test-matrix gates, stress/soak/chaos, restore drills and cutover;
* `pgctl lab` itself (D6 stub);
* live snapshots, guest reboot survival under load, and HA/Patroni.

## Troubleshooting

* **`/dev/kvm` permission denied** — `sudo usermod -aG kvm $USER`, log out/in;
  `ls -l /dev/kvm` must show the `kvm` group.
* **Host port already in use** — `ss -ltnp | grep -E ':(4000|4005|4101|4102|4103|4104|4095|5432|6432|6379|4090|22011)'`.
  Stop the dev server or change `LAB_SSH_PORT_BASE` (SSH only).
* **Image checksum mismatch** — delete `tools/lab/.cache/images/*` and retry,
  or pin `LAB_IMAGE_SHA512` / use `LAB_BASE_IMAGE` + checksum for an offline
  install.
* **First boot has no internet** — check the host's connectivity, then
  `./net.sh on`; inspect `./ssh.sh core 'sudo tail -100 /var/log/cloud-init-output.log'`.
* **cloud-init error** — `./ssh.sh store 'sudo cloud-init status --long'` and
  the log above; re-run `./up.sh --recreate` for a clean first boot.
* **VMs cannot ping each other** — the multicast group `230.0.0.1:1234` must
  not be blocked by a host firewall; use `--bridge` if multicast is filtered.
* **Bridge mode** — root-owned state; run every command with `sudo`
  (`sudo ./down.sh --destroy`). Prefer socket mode for routine work.
* **Snapshots refused** — run `./down.sh` first; snapshots are offline only.
* **Host key verification failed after `--recreate`** — the matrix/deploy SSH
  client uses `~/.ssh/known_hosts`, while `./ssh.sh` uses the lab file. Remove
  the old entries:
  `ssh-keygen -R '[127.0.0.11]:22011'; ssh-keygen -R '[127.0.0.12]:22012'; ssh-keygen -R '[127.0.0.13]:22013'`.
* **Disk full** — `./status.sh` prints free space; `--destroy` removes overlays,
  `./image.sh clean` removes the base image. A STRESS seed may need a larger
  `LAB_STORE_DISK` set before the first boot.

## Risks and limitations

* Lab only: passwordless sudo, HTTP/mTLS test certificates, no host firewall
  isolation between the host and the guests in bridge mode. Never expose it to
  an untrusted network.
* QEMU multicast is unencrypted L2; anyone on the host can join 230.0.0.1:1234.
* Socket mode is a user-mode NAT plus multicast, not a real switch; broadcast
  behaviour is adequate for ARP/ICMP/TCP but not a replacement for VLAN
  isolation.
* Offline guests have no time sync; use `chrony` only while online.
* The Debian `latest` URL moves. The cached checksum pins what was downloaded;
  for a reproducible rebuild pin `LAB_IMAGE_URL` to a dated snapshot.
* One host means no real machine loss, no Patroni/HA, no multi-host NIC
  failures; those still need the manual two-host lab.
* `--destroy` removes host keys/secrets but not any copy you made; snapshots
  contain guest-side secrets.
