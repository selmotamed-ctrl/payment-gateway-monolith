---
name: gortex-src-lifecycle-workers-14-dirs
description: "Work in the src/lifecycle_workers +14 dirs area — 773 symbols across 40 files (86% cohesion)"
---

# src/lifecycle_workers +14 dirs

773 symbols | 40 files | 86% cohesion

## When to Use

Use this skill when working on files in:
- `admin-back/api/forward.ts`
- `backend-rs/bins/core-rs/src/worker_runtime.rs`
- `backend-rs/bins/merchant-edge/src/contract.rs`
- `backend-rs/bins/merchant-edge/src/forward.rs`
- `backend-rs/bins/merchant-edge/src/limits.rs`
- `backend-rs/bins/merchant-edge/src/routes.rs`
- `backend-rs/bins/merchant-edge/src/schemas.rs`
- `backend-rs/bins/merchant-edge/src/upstream.rs`
- `backend-rs/bins/merchant-edge/src/validate.rs`
- `backend-rs/crates/pg-egress/src/webhook.rs`
- `backend-rs/crates/pg-guard/src/merchant_screening.rs`
- `backend-rs/crates/pg-ledger/src/reads.rs`
- `backend-rs/crates/pg-redis/src/cache.rs`
- `backend-rs/crates/pg-redis/src/invalidation.rs`
- `backend-rs/crates/pg-upstream/src/retry.rs`
- `backend-rs/crates/pg-workers/src/cases.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/audit_chain_anchor.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/commission_netting.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/kyb_expiry.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_report.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/calendar.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/expiry_notice.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/merchant_webhook.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/notification.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/outbox_notification.rs`
- `backend-rs/crates/pg-workers/src/notices.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/consistency_audit.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/expiry_housekeeping.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/statement_schedule.rs`
- `backend-rs/crates/pg-workers/tests/remaining_workers.rs`
- `merchant-back/api/forward.ts`

## Key Files

| File | Symbols |
|------|---------|
| `admin-back/api/forward.ts` | ForwardContext |
| `backend-rs/bins/core-rs/src/worker_runtime.rs` | interval |
| `backend-rs/bins/merchant-edge/src/contract.rs` | core_google_schema, core_email_verify_schema, core_email_resend_schema, core_json_record, core_application_patch_schema, ... |
| `backend-rs/bins/merchant-edge/src/forward.rs` | relay, core_schema, schema, enrich, new, ... |
| `backend-rs/bins/merchant-edge/src/limits.rs` | now, hit_at, key |
| `backend-rs/bins/merchant-edge/src/routes.rs` | new, group, pattern, method, action, ... |
| `backend-rs/bins/merchant-edge/src/schemas.rs` | report_set_default_schema, page_size, report_spec_publish_body_schema, attachment_params_schema, application_fields, ... |
| `backend-rs/bins/merchant-edge/src/upstream.rs` | method, to_reqwest_method |
| `backend-rs/bins/merchant-edge/src/validate.rs` | Nullable, length, 0, ObjectRule, Enum, ... |
| `backend-rs/crates/pg-egress/src/webhook.rs` | jitter_sample, base, apply_jitter |
| `backend-rs/crates/pg-guard/src/merchant_screening.rs` | entity_id, conn, action, entity_type, write_system_audit, ... |
| `backend-rs/crates/pg-ledger/src/reads.rs` | conn, system_equation, account_ids |
| `backend-rs/crates/pg-redis/src/cache.rs` | ttl_sec, normalize_ttl_seconds, ttl_is_clamped_to_one_second, ttl_sec, l1_ttl_ms |
| `backend-rs/crates/pg-redis/src/invalidation.rs` | capacity, new |
| `backend-rs/crates/pg-upstream/src/retry.rs` | Delete, Post, Put, Options, Patch, ... |
| `backend-rs/crates/pg-workers/src/cases.rs` | priority, action, now, SystemAudit, after, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/audit_chain_anchor.rs` | interval |
| `backend-rs/crates/pg-workers/src/compliance_workers/commission_netting.rs` | date, start_run, date, now, stats, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/kyb_expiry.rs` | interval |
| `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs` | record_failure, with_max_reply_bytes, document, chunk_size, with_chunk_size, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs` | interval |
| `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_report.rs` | now, calendar, periods_of, rule, interval |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs` | statement_source_id, run_once, config, SettlementGroup, job, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/calendar.rs` | with_holidays, rounding_matches_tofixed_two, value, date, holidays, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs` | AmlCases, DeadlineWorker, catchup_ms, batch_size, emergency_grace_hours, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/expiry_notice.rs` | interval, as_utc, now, cipher, run_once, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/merchant_webhook.rs` | latency_ms, now, timeout_ms, retryable, record_failure, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/mod.rs` | dispute_evidence_due_notice, merchant_id, due, conn, api_token_expiring_notice, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/notification.rs` | attempt, jitter_samples_are_stable_and_bounded, event_id, jitter_sample |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/outbox_notification.rs` | backoff_delay_ms, base_ms, interval, max_ms, attempt, ... |
| `backend-rs/crates/pg-workers/src/notices.rs` | event_key, user_id, lang, merchant_id, definition, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs` | verify_equation |
| `backend-rs/crates/pg-workers/src/remaining_workers/consistency_audit.rs` | interval |
| `backend-rs/crates/pg-workers/src/remaining_workers/expiry_housekeeping.rs` | value, subject_types_are_normalized_like_the_typescript_alias_map, approval_id, subject_id, conn, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs` | interval |
| `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs` | interval |
| `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs` | interval |
| `backend-rs/crates/pg-workers/src/remaining_workers/statement_schedule.rs` | interval |
| `backend-rs/crates/pg-workers/tests/remaining_workers.rs` | associated_data, PlainCipher, seal, address |
| `merchant-back/api/forward.ts` | ForwardContext |

## Entry Points

- `backend-rs/bins/merchant-edge/src/routes.rs::build_routes`

## Connected Communities

- **src/routes +69 dirs** (81 cross-edges)
- **merchant-edge/src · json** (46 cross-edges)
- **backup-daemon-rs/src +79 dirs** (46 cross-edges)
- **src/lifecycle_workers · build_communication_configurati…** (25 cross-edges)
- **crates · json** (9 cross-edges)
- **merchant-edge/src +7 dirs** (8 cross-edges)
- **src/lifecycle_workers · utc** (5 cross-edges)
- **src/lifecycle_workers · verdicts_carry_an_optional_reas…** (2 cross-edges)
- **src/compliance_workers +8 dirs** (2 cross-edges)
- **pg-workers/src · WorkerOutcome** (2 cross-edges)
- **src/synthetic_seed +21 dirs** (2 cross-edges)
- **pg-egress/src +2 dirs · new** (2 cross-edges)
- **src/pki +25 dirs** (2 cross-edges)
- **src/remaining_workers +19 dirs** (2 cross-edges)
- **src/compliance_workers · net_receivable_on** (1 cross-edges)
- **backup-daemon-rs/src +75 dirs** (1 cross-edges)
- **pg-egress/src · delay_after_attempt** (1 cross-edges)
- **src/remaining_workers · run_pass** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1493")
explore(operation:"context", task:"understand src/lifecycle_workers +14 dirs", format:"gcx")
relations(operation:"usages", target:{symbol:"backend-rs/bins/merchant-edge/src/routes.rs::build_routes"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
