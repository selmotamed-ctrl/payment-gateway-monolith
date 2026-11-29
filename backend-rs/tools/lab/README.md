# `tools/lab` — VM lab

The KVM harness lives in [`vm/`](vm/README.md). It boots three Debian 13
guests (`pg-lab-store`, `pg-lab-core`, `pg-lab-backup`) on an isolated
`10.77.0.0/24` L2, with SSH/network smoke checks, offline snapshots, per-lab
secrets and generated `lab.json` / `pgctl.toml` configurations.

```bash
cd backend-rs/tools/lab/vm
./up.sh --smoke
./status.sh
./down.sh --destroy
```

Nothing under `.cache/` or `.state/` is committed; see `vm/README.md` for the
full command reference, resource sizing, network model and limitations.
