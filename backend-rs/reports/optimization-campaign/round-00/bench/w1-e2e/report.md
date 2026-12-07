# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `r0-checkout-e2e`
- **Started:** 2026-12-06T22:05:47.565994691+00:00
- **Finished:** 2026-12-06T22:06:38.573702092+00:00
- **Env fingerprint:** `238ed219f23db553b8dedfd7f793bb90e88365572c75732326b2c297f69d0b28`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24d64-464b-730d-ac25-33612a36f086`
- Link pool: 64 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 25.17 | 302 | 0 | 8 | 313.3 | 462.3 | 494.7 | 508.3 | 508.3 |
| 16 | 50.67 | 608 | 0 | 15 | 312.6 | 466.7 | 496.4 | 510.0 | 522.7 |
| 32 | 99.58 | 1193 | 2 | 32 | 317.8 | 468.8 | 499.6 | 548.6 | 557.2 |
| 64 | 173.58 | 2078 | 5 | 63 | 356.7 | 508.5 | 566.1 | 645.7 | 656.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 173.58 journeys/s at concurrency 64 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (99.58/s achieved).
- **Limiting resource:** `ERRORS` — 2 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 318 ms → **~318 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 100% free, memory 100% free, PostgreSQL connections 100% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 2 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

No server samples were captured (SSH sampler disabled or unavailable). Resource saturation cannot be judged from this run.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 16 at 50.67 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** concurrency 32 at 99.58 journeys/s (concurrency 32: 2 failures, first error Some("PAYMENT_UNKNOWN"))

## Server during the run

- Samples: 0
- CPU cores: 0
- Max 1-minute load: 0.00
- Max CPU busy: 0%
- Max iowait: 0%
- Min available memory: 0 MiB
- Max memory used: 0%
- Max DB backends: 0 (0% of the connection limit)
- Max waiting locks: 0
- Commits: 0
- Rollbacks: 0
- WAL bytes: 0
- Deadlocks: 0

## Error codes

`PAYMENT_UNKNOWN` ×2, `PAYMENT_UNKNOWN` ×5

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

