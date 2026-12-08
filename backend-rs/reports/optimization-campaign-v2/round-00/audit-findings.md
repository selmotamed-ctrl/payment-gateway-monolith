# Round 0 — Baseline Audit Findings (no code changes)

Round 0 establishes the immutable baseline. No batch was executed; the "findings" are the measured
hot spots that shape R1-R10.

## Captured baseline

- W9 fresh install + SQLite dev parity: PASS. Fresh `migrate deploy` = 68 migrations, schema 48;
  GL shard widths 128 (clearing/fee/income/treasury) / 64 (merchant wallet) / 16 (AML/chargeback/
  commission/suspense); zero bench flags in the dev-parity Fake Rails run (295.4 j/s @ C=2).
- W1 fat-LTO: 930.85 / 1,210.60 / **1,284.55** / 1,229.80 / 1,179.35 / 1,166.30 j/s at
  C=8/16/32/64/96/128 (0 errors; C=32 p50 24.3 ms, p99 36.8 ms; postgres 780% + core 349% CPU).
- W2 co-located: 1,234.20 j/s @ C=32 (-3.92% vs W1), p99 49.2 ms, RSS recorded for all 9 services.
- W3: mixed 1,991.27 j/s @ C=64; checkout-page 32,881.70 req/s @ C=32; link-create 7,445.60/s @ C=8.
- W4 direct ledger: 1,828.9 / 8,818.6 / **11,174.1** / 10,744.1 / 9,951.0 posts/s at 1/8/16/32/64
  posters, D1-D5 PASS, 0.088-0.169 CPU ms/op.
- W5: `payment_attempts` HOT 3/437,696 = 0.00%; 27 indexes incl. 141 MB trigram GIN (idx_scan=0)
  and 96 MB merchant keyset cover (idx_scan=0); INSERT 90.4 s + three UPDATEs 75.3/71.8/64.8 s =
  302 s PG time over 145k payments; `LOAD_ATTEMPT_SQL` runs 3x per payment (37.9 s);
  `pg_current_wal_flush_lsn` 2x per payment (289,885 calls).
- W6 scale DB (521,406 attempts / 1,447,848 journal lines / 150,000 links / 301 merchants):
  idle 182.25 SQL/s (10,935 calls/60 s; target <50) and 0.70% core CPU; top idle SQL is
  operator_cases INSERT/lookup churn (646+695), platform_settings reads (600), notification
  templates (600), gateway_inquiry_schedules (600), `payment_attempts SET next_check_at` (600),
  notifications updates (600+300). Endpoint matrix: admin.transactions.p1 1,863 ms,
  admin.search.global 473 ms, admin.transactions.p500 298 ms, merchant.payments 104 ms,
  admin.stats.overview 40.6 ms, journal list 14.6 ms, merchant.wallets 23 ms.
- W8 adversarial: 64-way double-confirm PASS (1 journal entry, status SUCCEEDED, 0 5xx);
  64-way duplicate idempotency PASS (1 row); single-use 64-way: integrity PASS (1 allowed,
  27 blocked, 1 slot) but 36 HTTP 500 (`23505 payment_attempts_link_id_idempotency_key_key`);
  cross-tenant probe PASS (404/404/0 leaked); 0 panics in all service logs.

## Structural findings handed to later rounds

| Owner | Finding |
| :--- | :--- |
| R1 | Missing plain `payment_attempts(created_at)` btree drives the admin list from `rail_routes` and fetches 521k rows; count joins 6 tables; merchant `::text` scopes defeat 30 indexes; 2-char search OR prevents trigram use; dashboard scans the period twice. |
| R2 | 182 idle SQL/s: per-tick platform-settings/template reads; notification backlog updates; operator-case churn; `next_check_at` updates and claim re-reads; 21 feature-flag reads per search. |
| R4 | `payment_attempts` insert maintains 27 indexes; `LOAD_ATTEMPT_SQL` 3x/payment; link lock + slot in 2 statements; single-use 23505 -> 500. |
| R5 | midpoint fat build + W9 + W1-W6 + W8 comparison. |
| R6 | core-rs 349% CPU: string-keyed row decode, JSON allocations, uncompiled flow selectors, repeated WAL LSN query, log flush batching. |
| R7 | co-located tax 3.9%; object vault/backup daemon idle cost; `pgctl plan` chooses Compact (4 CPU) on a 16T/31GiB host. |
| R8 | synthetic_seed 500k OOM + 6-char namespace truncation + settlement collision; unmounted duplicate transactions module; wallet/GL totals windows. |
| R9 | 15-minute soak + chaos + SIGKILL recovery. |
| R10 | final fat build, full gate, executive comparison. |
