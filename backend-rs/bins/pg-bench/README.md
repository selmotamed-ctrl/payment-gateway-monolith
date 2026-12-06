# pg-bench

Env-driven load and stress benchmark for a deployed payment gateway.

It reads the same deployment document as `pgctl` (`deploy.env` or `pgctl.toml`), discovers the
public/edge endpoints, creates a namespaced merchant API token and payment-link pool, optionally
applies reversible test overrides, runs merchant-link and checkout journeys, samples the host,
cgroups and PostgreSQL over SSH at 1 Hz, and writes a Markdown + JSON + CSV report.

Capacity is decided by **resource saturation and the throughput plateau**, not by absolute latency:
a remote generator adds one network RTT per request. The report includes a measured network floor,
a server-side latency estimate and the per-tier CPU shares so the number can be interpreted.

**Never run it against production.** It creates real payment attempts, tokens and links on the
target, and the `capacity`/`stress` profiles temporarily raise edge limits and disable velocity
rules. Use a test deployment.

## Commands

```bash
# Resolve the target without contacting it
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env plan

# Health, route visibility, merchant login, DB/SSH checks and the network RTT probe
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env preflight

# Create the token + link pool and print the fixture directory
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env fixtures \
  --run-id bench-001 --links 6

# Resource stress: closed-loop concurrency levels (the capacity answer)
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env run \
  --run-id bench-stress-001 --profile stress --scenario checkout-e2e --closed-loop \
  --stages 4,8,16,32 --duration 15s --warmup 3s --links 6 --velocity relaxed

# Open-loop rate/latency curve (secondary, not the capacity knee)
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env run \
  --run-id bench-rate-001 --profile capacity --scenario checkout-e2e \
  --stages 1,2,4,6,8 --duration 10s --warmup 2s --links 6 --velocity relaxed

# Restore the recorded overrides if a run is killed before its cleanup
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env \
  cleanup --run reports/bench/bench-stress-001
```

`run` calls `cleanup` automatically. `cleanup` revokes the run's API token, cancels its still-pending
links and restores the route-health override, velocity rules, Fake Rails scenario and edge limiter
files from `fixtures.json`. A cleaned fixture directory is refused for a new run.

## Modes, profiles and scenarios

| Mode | Meaning |
| :--- | :--- |
| Open loop (default) | `--stages` are offered journeys/s. A request still running at the stage deadline is aborted and counted as `dropped`. Good for a rate/latency curve. |
| Closed loop (`--closed-loop`) | `--stages` are concurrency levels. Each worker sends the next journey immediately after the previous one completes; completed journeys/s are the measured throughput. In-flight requests at the deadline are reported as `cutoff` (one per worker), not errors. This is the stress mode. |

| Profile | What changes |
| :--- | :--- |
| `as-deployed` (default) | No capacity overrides. It measures the shipped policy, including velocity rules and edge/Nginx limits. |
| `capacity` | Disables active velocity rules and raises the checkout/merchant edge rate limits for the run (all restored). Use it for an open-loop knee, not to claim the shipped per-IP rate. |
| `stress` | Same overrides as `capacity`, plus the report's resource-saturation interpretation. Use it with `--closed-loop`. |

Scenarios: `link-create`, `checkout-page`, `checkout-initiate`, `checkout-confirm`, `checkout-e2e`
(page → initiate → confirm) and `mixed`. The checkout uses the seeded Edfali OTP rail; the OTP is
derived from the gateway reference and confirmation reaches `SUCCEEDED` only after the guard
pipeline, slot, ledger posting and Fake Rails response succeed.

## Output

`reports/bench/<run-id>/` contains:

- `report.md` — readiness, results, **stress result** (max throughput, saturation point, limiting
  resource, per-tier CPU, network floor, headroom), scaling projections, resource use per stage,
  the secondary latency view, server summary and overrides;
- `summary.json` — the same data machine-readable;
- `stages.csv`, `resources.csv` and `samples.jsonl` — stage results, per-stage resource joins and the
  raw 1 Hz host/DB/cgroup samples;
- `fixtures.json` — token id, links, recorded overrides and the `cleaned` marker (the token itself
  is stored in this 0600 file while the fixture is live; it is revoked and cleared by cleanup).

Raw latency is payer-perspective and includes the generator's RTT. The report shows the measured
network floor (RTT × requests per journey) and a server-side p50/p95/p99 estimate. The scaling table
is a projection from the measured resource point, not a measurement on larger hardware.

Recorded 2026-12-06 on the 2 vCPU / 3.9 GB single-host test deployment: closed-loop concurrency
16/32/48 gave 6.40/6.87/7.07 journeys/s (11 failures at 48), clean peak 6.87/s at concurrency 32,
CPU 96–100%, PostgreSQL the hottest tier. The full co-located pass is 5.60/6.53/s. The
pre-optimization baseline was 4.80/s at concurrency 16. See
`docs/reports/2026-12-06-checkout-path-optimization.md`.

## Safety rules

- Treat the deployment document as input, not as a reason to skip environment checks; `preflight`
  refuses an unhealthy stack unless `--allow-blockers` is explicit.
- Only use the reversible overrides; never edit the database or service configuration by hand
  between `fixtures` and `cleanup`.
- A single source IP cannot reach the stress knee under the shipped velocity/edge limits. If you use
  `--profile stress` or `--profile capacity`, quote the overrides next to the number.
- Reports must not contain secrets. `fixtures.json` is mode 0600 and is removed by the operator
  after the run; the Markdown/JSON report contains only the merchant e-mail and token id.
