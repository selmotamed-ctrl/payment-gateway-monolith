# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `r0-checkout-page`
- **Started:** 2026-12-06T22:06:39.659109546+00:00
- **Finished:** 2026-12-06T22:07:05.664400714+00:00
- **Env fingerprint:** `238ed219f23db553b8dedfd7f793bb90e88365572c75732326b2c297f69d0b28`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24d65-10f6-723f-a6cd-ac7d3860acfb`
- Link pool: 64 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 5038.38 | 40306 | 1 | 11 | 3.1 | 4.0 | 4.5 | 13.6 | 22.9 |
| 32 | 5189.00 | 41506 | 6 | 31 | 6.1 | 7.1 | 7.8 | 13.2 | 20.8 |
| 64 | 5170.12 | 41360 | 1 | 52 | 12.2 | 13.7 | 15.3 | 21.6 | 28.2 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 5189.00 journeys/s at concurrency 32 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 16 (5038.38/s achieved).
- **Limiting resource:** `ERRORS` — 1 failed requests in this stage.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 3 ms → **~3 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 100% free, memory 100% free, PostgreSQL connections 100% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 1 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

No server samples were captured (SSH sampler disabled or unavailable). Resource saturation cannot be judged from this run.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **First latency breach:** concurrency 16 at 5038.38 journeys/s (concurrency 16: 1 failures, first error Some("request to http://127.0.0.1:14103/api/v1/pay/pl_VlBqcqXhTV2451_m failed"))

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

`request to http://127.0.0.1:14103/api/v1/pay/pl_VlBqcqXhTV2451_m failed` ×1, `request to http://127.0.0.1:14103/api/v1/pay/pl_Fye_uNFWQbSycACT failed` ×1, `request to http://127.0.0.1:14103/api/v1/pay/pl_JREl2zgmT6GeSfGP failed` ×1, `request to http://127.0.0.1:14103/api/v1/pay/pl_NabCU5HdQjqmJhBA failed` ×1, `request to http://127.0.0.1:14103/api/v1/pay/pl_aH6HWmirTHKt67EC failed` ×2, `request to http://127.0.0.1:14103/api/v1/pay/pl_g16l-4Z3Rnyj2ycD failed` ×1, `request to http://127.0.0.1:14103/api/v1/pay/pl_GqeW74xuSDa8vkIb failed` ×1

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

