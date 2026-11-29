---
name: gortex-test-36-dirs
description: "Work in the test +36 dirs area — 1057 symbols across 78 files (77% cohesion)"
---

# test +36 dirs

1057 symbols | 78 files | 77% cohesion

## When to Use

Use this skill when working on files in:
- ``
- `admin-front/src/components/builders/model/assets.ts`
- `admin-front/src/components/guide/parts/LedgerTAccountVisualizer.tsx`
- `admin-front/src/components/ledger/accountLinesModel.ts`
- `admin-front/src/components/ledger/journalModel.ts`
- `admin-front/src/pages/finance/liquidity/routeCaps.ts`
- `admin-front/src/pages/join-requests/[id].tsx`
- `admin-front/src/pages/kyb/index.tsx`
- `admin-front/src/pages/kyb/kybReviewHelp.ts`
- `admin-front/src/pages/system/object-storage/index.tsx`
- `admin-front/src/utils/common/index.ts`
- `admin-front/src/utils/reports/jsonSpec.ts`
- `checkout-front/src/utils/common/index.ts`
- `core-back/api/internal/admin.ts`
- `core-back/api/internal/adminCommerce.ts`
- `core-back/api/internal/adminLedger.ts`
- `core-back/api/internal/checkout.ts`
- `core-back/api/internal/merchant.ts`
- `core-back/api/internal/objectStorage.ts`
- `core-back/engine/compliance/ReportingRuleEvaluator.ts`
- `core-back/engine/flow/DailyRouteVolume.ts`
- `core-back/engine/flow/DynamicRailEngine.ts`
- `core-back/engine/flow/NativeAdapterRegistry.ts`
- `core-back/engine/flow/VisibleRailsResolver.ts`
- `core-back/engine/ledger/CheckpointService.ts`
- `core-back/engine/ledger/InvariantVerifier.ts`
- `core-back/engine/ledger/LedgerPoster.ts`
- `core-back/engine/ledger/ShardRepair.ts`
- `core-back/engine/ledger/commissionNetting.ts`
- `core-back/engine/ledger/shardScaling.ts`
- `core-back/engine/runtime/attemptRepository.ts`
- `core-back/engine/runtime/platform.ts`
- `core-back/engine/workers/CommissionNettingWorker.ts`
- `core-back/engine/workers/LedgerCheckpointWorker.ts`
- `core-back/engine/workers/LedgerInvariantWorker.ts`
- `core-back/lib/attemptOutcomes.ts`
- `core-back/lib/merchantOps.ts`
- `core-back/lib/storageEngine/index.ts`
- `core-back/lib/storageEngine/ledgerShardWriter.ts`
- `core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts`
- `core-back/lib/storageEngine/shardBalances.ts`
- `core-back/lib/storageEngine/shardRouting.ts`
- `core-back/prisma/syntheticSeeder/builders.ts`
- `core-back/prisma/syntheticSeeder/generators/05_ledgerAndCheckpoints.ts`
- `core-back/prisma/syntheticSeeder/generators/07_disputesCashoutsAdjustments.ts`
- `core-back/prisma/syntheticSeeder/money.ts`
- `core-back/test/automation/commission-netting.test.ts`
- `core-back/test/automation/outbox-dead-letter.test.ts`
- `core-back/test/automation/refund-inquiry.test.ts`
- `core-back/test/edge-cases/catalog-140.test.ts`
- `core-back/test/edge-cases/helpers.ts`
- `core-back/test/engine/attempt-state-machine.test.ts`
- `core-back/test/engine/engine-hardening.test.ts`
- `core-back/test/engine/operator-cases-and-broadcast.test.ts`
- `core-back/test/engine/shard-scaler.test.ts`
- `core-back/test/engine/suspense-settlement.test.ts`
- `core-back/test/exhaustive/_harness.ts`
- `core-back/test/governance-execution.test.ts`
- `core-back/test/helpers/guardsFake.ts`
- `core-back/test/helpers/seederFixture.ts`
- `core-back/test/ledger-shard-repair.test.ts`
- `core-back/test/ledger-shard-scaling.test.ts`
- `core-back/test/load/ledger-load.ts`
- `core-back/test/notifications-and-gl-accounts.test.ts`
- `core-back/test/phase3-dynamic-engine-and-blueprints.test.ts`
- `core-back/test/remediation-high.test.ts`
- `core-back/test/reporting-rule-evaluator.test.ts`
- `core-back/test/security-regressions/h7-rounding.test.ts`
- `core-back/test/storage-engine/ledger-shards.test.ts`
- `core-back/test/storage-engine/performance/storage-performance.test.ts`
- `core-back/test/storage-engine/performance/write-path-benchmark.test.ts`
- `core-back/test/storage-engine/primitives.test.ts`
- `deploy/backup-daemon/src/pgNativeEngine.ts`
- `deploy/deploy.ts`
- `deploy/test-matrix/gates.ts`
- `fake-rails-back/api/rails/common.ts`
- `merchant-front/src/utils/common/index.ts`
- `packages/ui/src/charts/PgStatBarChartCard.tsx`

## Key Files

| File | Symbols |
|------|---------|
| `` | flat, toFixed |
| `admin-front/src/components/builders/model/assets.ts` | bytes, formatBytes |
| `admin-front/src/components/guide/parts/LedgerTAccountVisualizer.tsx` | money, value |
| `admin-front/src/components/ledger/accountLinesModel.ts` | totals, netChangeOf, accountType |
| `admin-front/src/components/ledger/journalModel.ts` | line, sameSide, accountType, EntryTotals, totals, ... |
| `admin-front/src/pages/finance/liquidity/routeCaps.ts` | processed, RouteCapView, CapTone, exhausted, reported, ... |
| `admin-front/src/pages/join-requests/[id].tsx` | formatBytes, value |
| `admin-front/src/pages/kyb/index.tsx` | headers.Value |
| `admin-front/src/pages/kyb/kybReviewHelp.ts` | value, formatBytes |
| `admin-front/src/pages/system/object-storage/index.tsx` | formatBytes, bytes |
| `admin-front/src/utils/common/index.ts` | bytes, bytesValueToReadable, value, fixed, n |
| `admin-front/src/utils/reports/jsonSpec.ts` | formatBytes, bytes |
| `checkout-front/src/utils/common/index.ts` | bytesValueToReadable, n, bytes, value, fixed |
| `core-back/api/internal/admin.ts` | amlHold, row, merchantWallet, currency, cashoutByCurrency, ... |
| `core-back/api/internal/adminCommerce.ts` | storedDebitPositive, walletNaturalBalance, assertOwnershipWithinLimit, others, percent, ... |
| `core-back/api/internal/adminLedger.ts` | debit, amount, LineTotals, currencies, credit, ... |
| `core-back/api/internal/checkout.ts` | cost, tier, tiers, value, record, ... |
| `core-back/api/internal/merchant.ts` | owners, owner, decryptOwnerIdentifiers, decrypted, ciphertext |
| `core-back/api/internal/objectStorage.ts` | safeObjectRow, row |
| `core-back/engine/compliance/ReportingRuleEvaluator.ts` | conditions, ReportingEvaluationAttempt, record, conditionsMatch, merchantIds, ... |
| `core-back/engine/flow/DailyRouteVolume.ts` | timeZone, formatter, cached, zoneFormatter |
| `core-back/engine/flow/DynamicRailEngine.ts` | attempt, amountWithinTolerance, settled, attempt, context, ... |
| `core-back/engine/flow/NativeAdapterRegistry.ts` | decimalToString, code, value, get |
| `core-back/engine/flow/VisibleRailsResolver.ts` | route, effectiveCost, route, amount, processed, ... |
| `core-back/engine/ledger/CheckpointService.ts` | glAccountId, glAccountId, verdict, shards, lineSeq, ... |
| `core-back/engine/ledger/InvariantVerifier.ts` | accountType, debitPositiveBalance, naturalBalance |
| `core-back/engine/ledger/LedgerPoster.ts` | value, places, value, LedgerScenarioInput, decimalString, ... |
| `core-back/engine/ledger/ShardRepair.ts` | policy, tx, lines, ShardRepairMode, plan, ... |
| `core-back/engine/ledger/commissionNetting.ts` | remainder, input, createCashoutCommissionNetting, parts, options, ... |
| `core-back/engine/ledger/shardScaling.ts` | db, input, newWidth, result, ApplyShardWidthInput, ... |
| `core-back/engine/runtime/attemptRepository.ts` | ownershipModeOf, masked, value, toAttempt, attemptId, ... |
| `core-back/engine/runtime/platform.ts` | lsn, consumeCommitLsn, attemptId |
| `core-back/engine/workers/CommissionNettingWorker.ts` | runAtMinutes, poster, run, proposedByCurrency, agingCaseSlaHours, ... |
| `core-back/engine/workers/LedgerCheckpointWorker.ts` | deps, autoRepair, maxAgeMs, failing, now, ... |
| `core-back/engine/workers/LedgerInvariantWorker.ts` | deps, onDrift, drift, result, constructor, ... |
| `core-back/lib/attemptOutcomes.ts` | successRatePercent, succeeded, counted |
| `core-back/lib/merchantOps.ts` | merchantWalletBalance, rows, byCurrency, walletAccountIds, live, ... |
| `core-back/lib/storageEngine/index.ts` | cacheOk, started, logsOk, cacheDetail, work, ... |
| `core-back/lib/storageEngine/ledgerShardWriter.ts` | from, glAccountId, ensureAccountShards, width, executor, ... |
| `core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts` | entry, ttlSec, MemoryCacheAdapter, loader, pending, ... |
| `core-back/lib/storageEngine/shardBalances.ts` | shardId, shardKey, filtered, rows, db, ... |
| `core-back/lib/storageEngine/shardRouting.ts` | key, accountIds, line, shardId, effective, ... |
| `core-back/prisma/syntheticSeeder/builders.ts` | value, newGlAccount, input, formatMoney, line, ... |
| `core-back/prisma/syntheticSeeder/generators/05_ledgerAndCheckpoints.ts` | glAccountId, glAccountId, checkpointAt, width, accountType, ... |
| `core-back/prisma/syntheticSeeder/generators/07_disputesCashoutsAdjustments.ts` | attempt, commission, splitCommission, total, amount |
| `core-back/prisma/syntheticSeeder/money.ts` | amount, dirhams, value, value, raw, ... |
| `core-back/test/automation/commission-netting.test.ts` | trigger, catalog, netInTx, dryRun, runKey |
| `core-back/test/automation/outbox-dead-letter.test.ts` | raiseCase, input |
| `core-back/test/automation/refund-inquiry.test.ts` | amount, adjustmentId, attempt, engine.refund |
| `core-back/test/edge-cases/catalog-140.test.ts` | approvalRequest.findUnique |
| `core-back/test/edge-cases/helpers.ts` | scenario, attempts.getAttempt, id, reconciliation.findStatementSourceById, id, ... |
| `core-back/test/engine/attempt-state-machine.test.ts` | flowProvider.getSteps, phase |
| `core-back/test/engine/engine-hardening.test.ts` | id, attempts.getAttempt |
| `core-back/test/engine/operator-cases-and-broadcast.test.ts` | attempts.getAttempt, id |
| `core-back/test/engine/shard-scaler.test.ts` | bumpsOf, lines, keys, input |
| `core-back/test/engine/suspense-settlement.test.ts` | value, amountOf |
| `core-back/test/exhaustive/_harness.ts` | client, client, verifyInvariant, InvariantSnapshot, assertZeroDrift, ... |
| `core-back/test/governance-execution.test.ts` | amountOf, row |
| `core-back/test/helpers/guardsFake.ts` | journalLine.create, line, journalLine.create, amount, amount, ... |
| `core-back/test/helpers/seederFixture.ts` | accountType, id, gl |
| `core-back/test/ledger-shard-repair.test.ts` | policy, overrides |
| `core-back/test/ledger-shard-scaling.test.ts` | glAccountId, newWidth, scale, extra, expectedOldWidth |
| `core-back/test/load/ledger-load.ts` | lines, error, picked, providerFee, refId, ... |
| `core-back/test/notifications-and-gl-accounts.test.ts` | assertion, value, key, key, previous, ... |
| `core-back/test/phase3-dynamic-engine-and-blueprints.test.ts` | id, attempts.getAttempt |
| `core-back/test/remediation-high.test.ts` | amountOf, amount, amount, adjustmentId, _attempt, ... |
| `core-back/test/reporting-rule-evaluator.test.ts` | id, attempts.getAttempt |
| `core-back/test/security-regressions/h7-rounding.test.ts` | profile, over |
| `core-back/test/storage-engine/ledger-shards.test.ts` | line, current, accountId, lines, amount, ... |
| `core-back/test/storage-engine/performance/storage-performance.test.ts` | label, report, value |
| `core-back/test/storage-engine/performance/write-path-benchmark.test.ts` | report, value, name |
| `core-back/test/storage-engine/primitives.test.ts` | toString |
| `deploy/backup-daemon/src/pgNativeEngine.ts` | status, lagBytes, alertBytes, tooFar, streamHealthTarget, ... |
| `deploy/deploy.ts` | steps, renderStepTimings, endedAt |
| `deploy/test-matrix/gates.ts` | loadSummary, result |
| `fake-rails-back/api/rails/common.ts` | safe, integer, wire, normalizeAmount, numeric, ... |
| `merchant-front/src/utils/common/index.ts` | bytesValueToReadable, fixed, value, bytes, n |
| `packages/ui/src/charts/PgStatBarChartCard.tsx` | value, value, axisLabel.formatter, compactNumber |

## Connected Communities

- **test +225 dirs** (64 cross-edges)
- **api/internal +70 dirs** (23 cross-edges)
- **builders/model +20 dirs** (13 cross-edges)
- **e2e/admin +191 dirs** (7 cross-edges)
- **engine/ledger +13 dirs** (7 cross-edges)
- **builders/model +87 dirs** (7 cross-edges)
- **test +67 dirs** (6 cross-edges)
- **engine/workers +15 dirs** (5 cross-edges)
- **engine/workers +2 dirs · tick** (4 cross-edges)
- **tools/parity +11 dirs** (4 cross-edges)
- **backup-daemon/src +33 dirs** (3 cross-edges)
- **storageEngine +10 dirs** (3 cross-edges)
- **syntheticSeeder/generators +5 dirs** (3 cross-edges)
- **test/automation +27 dirs** (2 cross-edges)
- **components/guide +52 dirs** (2 cross-edges)
- **platform/components +26 dirs** (2 cross-edges)
- **test/helpers · nextId** (2 cross-edges)
- **test/automation +2 dirs · writeStepLog** (1 cross-edges)
- **test/exhaustive · dec** (1 cross-edges)
- **objectStorageSdk +5 dirs** (1 cross-edges)
- **engine/flow +3 dirs** (1 cross-edges)
- **test/engine +8 dirs** (1 cross-edges)
- **core-back/lib +1 dirs · can** (1 cross-edges)
- **engine/ledger · zonedDayClock** (1 cross-edges)
- **engine/ledger · nettingRefId** (1 cross-edges)
- **engine · canarySelected** (1 cross-edges)
- **engine/runtime +3 dirs** (1 cross-edges)
- **tools/golden +1 dirs · shardIdForAttempt** (1 cross-edges)
- **engine/compliance · isScheduledReturnRule** (1 cross-edges)
- **test +3 dirs · seedGlAccount** (1 cross-edges)
- **api/protected +17 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1887")
explore(operation:"context", task:"understand test +36 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
