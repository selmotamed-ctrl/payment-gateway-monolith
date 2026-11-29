---
name: gortex-engine-workers-15-dirs
description: "Work in the engine/workers +15 dirs area — 796 symbols across 64 files (82% cohesion)"
---

# engine/workers +15 dirs

796 symbols | 64 files | 82% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs`
- `core-back/engine/db/rawRows.ts`
- `core-back/engine/db/repositories.ts`
- `core-back/engine/ledger/ledgerAlerts.ts`
- `core-back/engine/ledger/partitionMaintenance.ts`
- `core-back/engine/routeHealth/GatewayHealthWorker.ts`
- `core-back/engine/workers/AuditChainAnchorWorker.ts`
- `core-back/engine/workers/BackgroundJobWorker.ts`
- `core-back/engine/workers/CommissionNettingWorker.ts`
- `core-back/engine/workers/ConsistencyAuditWorker.ts`
- `core-back/engine/workers/DeadlineWorker.ts`
- `core-back/engine/workers/ExpiryHousekeepingWorker.ts`
- `core-back/engine/workers/ExpiryNoticeWorker.ts`
- `core-back/engine/workers/ExpirySweeperWorker.ts`
- `core-back/engine/workers/InboundInboxWorker.ts`
- `core-back/engine/workers/JournalPartitionWorker.ts`
- `core-back/engine/workers/KybExpiryWorker.ts`
- `core-back/engine/workers/KybScanWorker.ts`
- `core-back/engine/workers/LedgerCheckpointWorker.ts`
- `core-back/engine/workers/LedgerInvariantWorker.ts`
- `core-back/engine/workers/LedgerShardScalerWorker.ts`
- `core-back/engine/workers/MerchantWebhookWorker.ts`
- `core-back/engine/workers/OutboxNotificationWorker.ts`
- `core-back/engine/workers/PeriodicScreeningWorker.ts`
- `core-back/engine/workers/PollWorker.ts`
- `core-back/engine/workers/ReconciliationFollowUp.ts`
- `core-back/engine/workers/RegulatoryReportWorker.ts`
- `core-back/engine/workers/RetentionWorker.ts`
- `core-back/engine/workers/StaleUnknownAttempts.ts`
- `core-back/engine/workers/StatementScheduleWorker.ts`
- `core-back/engine/workers/automationCases.ts`
- `core-back/engine/workers/deadlines/caseDeadlines.ts`
- `core-back/engine/workers/deadlines/cashoutDeadlines.ts`
- `core-back/engine/workers/deadlines/common.ts`
- `core-back/engine/workers/deadlines/disputeDeadlines.ts`
- `core-back/engine/workers/deadlines/emergencyDeadlines.ts`
- `core-back/engine/workers/deadlines/reportDeadlines.ts`
- `core-back/engine/workers/productionRuntime.ts`
- `core-back/engine/workers/workerCursorStore.ts`
- `core-back/engine/workers/workerRuntime.ts`
- `core-back/lib/automationNotices.ts`
- `core-back/lib/storageEngine/shardBalances.ts`
- `core-back/lib/storageEngine/utcSession.ts`
- `core-back/scripts/repair-journal-default-partition.ts`
- `core-back/test/automation/audit-chain-anchor.test.ts`
- `core-back/test/automation/commission-netting.test.ts`
- `core-back/test/automation/deadline-worker.test.ts`
- `core-back/test/automation/expiry-housekeeping.test.ts`
- `core-back/test/automation/join-request-expiry.test.ts`
- `core-back/test/automation/journal-partition.test.ts`
- `core-back/test/automation/kyb-scan.test.ts`
- `core-back/test/automation/merchant-webhooks.test.ts`
- `core-back/test/automation/platform-monitor.test.ts`
- `core-back/test/automation/reconciliation-follow-up.test.ts`
- `core-back/test/automation/regulatory-reports.test.ts`
- `core-back/test/automation/statement-schedule.test.ts`
- `core-back/test/automation/worker-health-registry.test.ts`
- `core-back/test/e2e/postgres-payment.test.ts`
- `core-back/test/exhaustive/02-ledger/checkpoints-and-invariant.test.ts`
- `core-back/test/exhaustive/06-concurrency/multi-node-workers-skip-locked.test.ts`
- `core-back/test/exhaustive/06-concurrency/single-and-multi-use-slot-races.test.ts`
- `core-back/test/exhaustive/_harness.ts`
- `core-back/test/load/ledger-load.ts`
- `fake-rails-front/src/pages/transactions/index.tsx`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs` | EmergencyReverter |
| `core-back/engine/db/rawRows.ts` | value, T, toCamelRows |
| `core-back/engine/db/repositories.ts` | findLiveJobForReference, jobType, referenceType, referenceId, tx |
| `core-back/engine/ledger/ledgerAlerts.ts` | db, inTransaction, input, db, T, ... |
| `core-back/engine/ledger/partitionMaintenance.ts` | inspectJournalPartitions, options, error, isMissingRelation, T, ... |
| `core-back/engine/routeHealth/GatewayHealthWorker.ts` | GatewayHealthWorkerDeps |
| `core-back/engine/workers/AuditChainAnchorWorker.ts` | AuditChainAnchorWorkerDeps |
| `core-back/engine/workers/BackgroundJobWorker.ts` | BackgroundJobWorkerDeps |
| `core-back/engine/workers/CommissionNettingWorker.ts` | Any |
| `core-back/engine/workers/ConsistencyAuditWorker.ts` | drifted, tick, constructor, scoped, repaired, ... |
| `core-back/engine/workers/DeadlineWorker.ts` | lastSummary, deps, runners.cashouts, summary, runners.emergency, ... |
| `core-back/engine/workers/ExpiryHousekeepingWorker.ts` | lastSummary, row, done, now, row, ... |
| `core-back/engine/workers/ExpiryNoticeWorker.ts` | context, days, notify, reverify, row, ... |
| `core-back/engine/workers/ExpirySweeperWorker.ts` | statusPlaceholders, result, substatusPlaceholder, now, lockExpiredAttempts, ... |
| `core-back/engine/workers/InboundInboxWorker.ts` | InboundInboxWorkerDeps |
| `core-back/engine/workers/JournalPartitionWorker.ts` | deps, raiseCase, caseSlaHours, ensureError, created, ... |
| `core-back/engine/workers/KybExpiryWorker.ts` | KybExpiryWorkerOptions |
| `core-back/engine/workers/KybScanWorker.ts` | document, failures, kind, scanOne, delay, ... |
| `core-back/engine/workers/LedgerCheckpointWorker.ts` | LedgerCheckpointWorkerDeps |
| `core-back/engine/workers/LedgerInvariantWorker.ts` | LedgerInvariantWorkerDeps |
| `core-back/engine/workers/LedgerShardScalerWorker.ts` | LedgerShardScalerWorkerDeps |
| `core-back/engine/workers/MerchantWebhookWorker.ts` | disabled, disableAfterMs, lanes, days, concurrency, ... |
| `core-back/engine/workers/OutboxNotificationWorker.ts` | OutboxNotificationWorkerDeps |
| `core-back/engine/workers/PeriodicScreeningWorker.ts` | PeriodicScreeningWorkerDeps |
| `core-back/engine/workers/PollWorker.ts` | PollWorkerDeps, result, elapsedSeconds, attempt, escalateUnknown, ... |
| `core-back/engine/workers/ReconciliationFollowUp.ts` | runId, exceptionCase, item, UNKNOWN_ATTEMPT_SUBJECT_KEY, evidence, ... |
| `core-back/engine/workers/RegulatoryReportWorker.ts` | now, tick, builders, rules, now, ... |
| `core-back/engine/workers/RetentionWorker.ts` | RetentionWorkerDeps |
| `core-back/engine/workers/StaleUnknownAttempts.ts` | UNKNOWN_ATTEMPT_SUBJECT_KEY, escalate, context, attemptId, attempt |
| `core-back/engine/workers/StatementScheduleWorker.ts` | error, opened, now, satisfied, singleton, ... |
| `core-back/engine/workers/automationCases.ts` | isUniqueViolation, input, meta, error, created, ... |
| `core-back/engine/workers/deadlines/caseDeadlines.ts` | Any, row, processed, reminders, due, ... |
| `core-back/engine/workers/deadlines/cashoutDeadlines.ts` | slaBusinessHours, reached, claimed, open, reachedCashoutStages, ... |
| `core-back/engine/workers/deadlines/common.ts` | sent, subjectId, input, staffByRole, DeadlineSubjectType, ... |
| `core-back/engine/workers/deadlines/disputeDeadlines.ts` | expired, row, runDisputeDeadlines, ctx, index, ... |
| `core-back/engine/workers/deadlines/emergencyDeadlines.ts` | previous, approvals, lifted, ctx, input, ... |
| `core-back/engine/workers/deadlines/reportDeadlines.ts` | row, due, upcoming, row, processed, ... |
| `core-back/engine/workers/productionRuntime.ts` | start, worker, result, sender.send, notification, ... |
| `core-back/engine/workers/workerCursorStore.ts` | logger |
| `core-back/engine/workers/workerRuntime.ts` | line, error, value, factor, raw, ... |
| `core-back/lib/automationNotices.ts` | address, value, queueNotice, rows, db, ... |
| `core-back/lib/storageEngine/shardBalances.ts` | ShardBalanceRow, db, rows, accountIds, loadShardBalanceRows |
| `core-back/lib/storageEngine/utcSession.ts` | rows, db, readSessionTimeZone, row |
| `core-back/scripts/repair-journal-default-partition.ts` | main, apply, result, entry |
| `core-back/test/automation/audit-chain-anchor.test.ts` | table, anchors |
| `core-back/test/automation/commission-netting.test.ts` | action, auditCount, entityId |
| `core-back/test/automation/deadline-worker.test.ts` | audits, input, w.audit, entityId, action, ... |
| `core-back/test/automation/expiry-housekeeping.test.ts` | auditCount, action, entityId |
| `core-back/test/automation/join-request-expiry.test.ts` | entityId, auditCount |
| `core-back/test/automation/journal-partition.test.ts` | patched.get, target, overrides, property, inspection, ... |
| `core-back/test/automation/kyb-scan.test.ts` | action, id, audits |
| `core-back/test/automation/merchant-webhooks.test.ts` | endpointRow, endpointId, ciphertext, deliveriesOf, openSecret, ... |
| `core-back/test/automation/platform-monitor.test.ts` | values, sql, $queryRawUnsafe |
| `core-back/test/automation/reconciliation-follow-up.test.ts` | maxCases, followUp |
| `core-back/test/automation/regulatory-reports.test.ts` | returnCode, reportsOf, stage, stageCount, id |
| `core-back/test/automation/statement-schedule.test.ts` | active, id |
| `core-back/test/automation/worker-health-registry.test.ts` | leaderElection.tryAcquire, baseOptions, now, registry, extra |
| `core-back/test/e2e/postgres-payment.test.ts` | error, probeDatabase |
| `core-back/test/exhaustive/02-ledger/checkpoints-and-invariant.test.ts` | accountId, accountId, rows, journalBalance, shardRows |
| `core-back/test/exhaustive/06-concurrency/multi-node-workers-skip-locked.test.ts` | rows, readJob, id |
| `core-back/test/exhaustive/06-concurrency/single-and-multi-use-slot-races.test.ts` | readLink, linkId, rows |
| `core-back/test/exhaustive/_harness.ts` | listCheckConstraints, rows, listTriggers, client, client, ... |
| `core-back/test/load/ledger-load.ts` | T, q, sql, args |
| `fake-rails-front/src/pages/transactions/index.tsx` | inspect, id, onClick |

## Connected Communities

- **test +225 dirs** (42 cross-edges)
- **api/internal +70 dirs** (10 cross-edges)
- **tools/parity +11 dirs** (9 cross-edges)
- **workers/deadlines +3 dirs** (8 cross-edges)
- **test +36 dirs** (7 cross-edges)
- **builders/model +87 dirs** (6 cross-edges)
- **test +67 dirs** (6 cross-edges)
- **engine/workers +2 dirs · tick** (4 cross-edges)
- **e2e/admin +191 dirs** (2 cross-edges)
- **api/protected +17 dirs** (2 cross-edges)
- **engine · purgeAttempts** (2 cross-edges)
- **engine/db +3 dirs · postSettlementSweeps** (2 cross-edges)
- **components/guide +52 dirs** (1 cross-edges)
- **core-back/lib +15 dirs** (1 cross-edges)
- **test +39 dirs** (1 cross-edges)
- **engine/db · toCamelRow** (1 cross-edges)
- **engine/db +3 dirs · model** (1 cross-edges)
- **core-back/lib · parseField** (1 cross-edges)
- **workers/regulatory** (1 cross-edges)
- **tools/golden +1 dirs · webhookCases** (1 cross-edges)
- **reportEngineSdk/verifier +5 dirs** (1 cross-edges)
- **test/automation +27 dirs** (1 cross-edges)
- **backup-daemon/src +33 dirs** (1 cross-edges)
- **engine/runtime +3 dirs** (1 cross-edges)
- **components/search +30 dirs** (1 cross-edges)
- **pages/kyb +49 dirs** (1 cross-edges)
- **objectStorageSdk +5 dirs** (1 cross-edges)
- **compliance/reporting · generateOne** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-2264")
explore(operation:"context", task:"understand engine/workers +15 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
