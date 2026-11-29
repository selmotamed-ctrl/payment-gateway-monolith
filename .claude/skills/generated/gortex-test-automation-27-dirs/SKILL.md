---
name: gortex-test-automation-27-dirs
description: "Work in the test/automation +27 dirs area — 1385 symbols across 74 files (81% cohesion)"
---

# test/automation +27 dirs

1385 symbols | 74 files | 81% cohesion

## When to Use

Use this skill when working on files in:
- `admin-front/src/components/guide/widgets/AttemptStateExplorer.tsx`
- `admin-front/src/pages/credential-sets/index.tsx`
- `core-back/api/internal/checkout.ts`
- `core-back/api/internal/merchant.ts`
- `core-back/api/middleware/authDoubleCheck.ts`
- `core-back/engine/apiConsumer/ApiConsumer.ts`
- `core-back/engine/apiConsumer/ConsumerRegistry.ts`
- `core-back/engine/compliance/ReportingRuleEvaluator.ts`
- `core-back/engine/compliance/tippingOff.ts`
- `core-back/engine/db/ports.ts`
- `core-back/engine/db/repositories.ts`
- `core-back/engine/flow/DailyRouteVolume.ts`
- `core-back/engine/flow/DynamicRailEngine.ts`
- `core-back/engine/flow/NativeAdapterRegistry.ts`
- `core-back/engine/guards/AttemptGuardPipeline.ts`
- `core-back/engine/guards/MerchantScreeningService.ts`
- `core-back/engine/guards/ScreeningProvider.ts`
- `core-back/engine/ledger/ledgerAlerts.ts`
- `core-back/engine/reconciliation/StatementIngestor.ts`
- `core-back/engine/runtime/attemptRepository.ts`
- `core-back/engine/runtime/callbackVerifier.ts`
- `core-back/engine/runtime/computeRegistry.ts`
- `core-back/engine/runtime/flowProvider.ts`
- `core-back/engine/runtime/slotStore.ts`
- `core-back/engine/transforms/TransformPipeline.ts`
- `core-back/engine/workers/BackgroundJobHandlers.ts`
- `core-back/engine/workers/InboundInboxWorker.ts`
- `core-back/engine/workers/PeriodicScreeningWorker.ts`
- `core-back/engine/workers/ReconciliationFollowUp.ts`
- `core-back/engine/workers/productionRuntime.ts`
- `core-back/index.ts`
- `core-back/lib/error/index.ts`
- `core-back/lib/invalidationBus/index.ts`
- `core-back/lib/storageEngine/outboxWorkers.ts`
- `core-back/test/automation/audit-chain-anchor.test.ts`
- `core-back/test/automation/expiry-housekeeping.test.ts`
- `core-back/test/automation/expiry-notice.test.ts`
- `core-back/test/automation/join-request-expiry.test.ts`
- `core-back/test/automation/journal-partition.test.ts`
- `core-back/test/automation/platform-monitor.test.ts`
- `core-back/test/automation/reconciliation-follow-up.test.ts`
- `core-back/test/automation/refund-inquiry.test.ts`
- `core-back/test/automation/regulatory-reports.test.ts`
- `core-back/test/automation/stale-unknown-attempts.test.ts`
- `core-back/test/automation/statement-schedule.test.ts`
- `core-back/test/background-jobs.test.ts`
- `core-back/test/callback-inbound-handler.test.ts`
- `core-back/test/compliance-input-validation.test.ts`
- `core-back/test/edge-cases/catalog-140.test.ts`
- `core-back/test/edge-cases/helpers.ts`
- `core-back/test/engine/checkout-slot-composition.test.ts`
- `core-back/test/engine/engine-hardening.test.ts`
- `core-back/test/engine/ledger.test.ts`
- `core-back/test/engine/suspense-settlement.test.ts`
- `core-back/test/engine/transform-pipeline.test.ts`
- `core-back/test/expiry-sweeper-aml.test.ts`
- `core-back/test/expiry-sweeper-point-of-no-return.test.ts`
- `core-back/test/hardening-gap-regressions.test.ts`
- `core-back/test/helpers/backgroundJobFake.ts`
- `core-back/test/helpers/fakeCheckpointDb.ts`
- `core-back/test/helpers/fakeRepositories.ts`
- `core-back/test/helpers/guardsFake.ts`
- `core-back/test/helpers/retentionFake.ts`
- `core-back/test/notifications-and-gl-accounts.test.ts`
- `core-back/test/runtime/production-adapters.test.ts`
- `core-back/test/runtime/rotating-refresh-token.test.ts`
- `core-back/test/security-regressions/c2-mfa.test.ts`
- `core-back/test/security-regressions/commerce-status-enforcement.test.ts`
- `core-back/test/security-regressions/h8-webhook.test.ts`
- `core-back/test/security-regressions/m4-idempotency.test.ts`
- `core-back/test/security-regressions/review-2026-11-16.test.ts`
- `core-back/test/storage-engine/helpers/db.ts`
- `core-back/test/storage-engine/performance/ledger-query-pruning-and-accuracy.test.ts`
- `external-call::dep:ipaddr.js`

## Key Files

| File | Symbols |
|------|---------|
| `admin-front/src/components/guide/widgets/AttemptStateExplorer.tsx` | result, apply, eventId |
| `admin-front/src/pages/credential-sets/index.tsx` | message, cause, verify, row |
| `core-back/api/internal/checkout.ts` | typeCode, mode, raw, offset, buildClientAction, ... |
| `core-back/api/internal/merchant.ts` | resolveFourEyesSetting, candidate, assertUploadSignature, allowedMimes, detectUploadMime, ... |
| `core-back/api/middleware/authDoubleCheck.ts` | prefix, prefixLength, address, cidrList, address, ... |
| `core-back/engine/apiConsumer/ApiConsumer.ts` | embedded, ipv4, address, CredentialEntry, isPublicIpAddress, ... |
| `core-back/engine/apiConsumer/ConsumerRegistry.ts` | options, constructor, bus |
| `core-back/engine/compliance/ReportingRuleEvaluator.ts` | constructor, client |
| `core-back/engine/compliance/tippingOff.ts` | template, assertNoTippingOff, subject |
| `core-back/engine/db/ports.ts` | PrismaLike, Repositories |
| `core-back/engine/db/repositories.ts` | patch, updateMerchant, tx, updateJoinRequest, id, ... |
| `core-back/engine/flow/DailyRouteVolume.ts` | timeZone, read, type, formatter, part, ... |
| `core-back/engine/flow/DynamicRailEngine.ts` | FlowProvider, SlotReservation |
| `core-back/engine/flow/NativeAdapterRegistry.ts` | register, unregister, NativeAdapterRegistry, adapters, adapter, ... |
| `core-back/engine/guards/AttemptGuardPipeline.ts` | repositories, run, clock, guard, AttemptGuardPipelineDeps, ... |
| `core-back/engine/guards/MerchantScreeningService.ts` | now, options, ScreeningOutcome, confirmedMatches, severity, ... |
| `core-back/engine/guards/ScreeningProvider.ts` | ScreeningMatch, MockScreeningProviderOptions, ScreeningResultCode |
| `core-back/engine/ledger/ledgerAlerts.ts` | db, raced, find, created, ensureLedgerSystemActor, ... |
| `core-back/engine/reconciliation/StatementIngestor.ts` | FeeVariancePoster, feeVariancePoster, xlsxParser, deps, clock, ... |
| `core-back/engine/runtime/attemptRepository.ts` | PrismaAttemptRepository, client, constructor, client |
| `core-back/engine/runtime/callbackVerifier.ts` | headers, sourceIp, secretKeyRef, profile, value, ... |
| `core-back/engine/runtime/computeRegistry.ts` | expiresAt, requestId, row, ComputeOperation, settled, ... |
| `core-back/engine/runtime/flowProvider.ts` | client, phase, flowPhase, getSteps, PrismaFlowProvider, ... |
| `core-back/engine/runtime/slotStore.ts` | transaction, client, linkId, commitSlot, rows, ... |
| `core-back/engine/transforms/TransformPipeline.ts` | current, apply, pipe, context, value, ... |
| `core-back/engine/workers/BackgroundJobHandlers.ts` | ReconciliationJobHandlerDeps, deps, deps, AdjustmentJobHandlerDeps |
| `core-back/engine/workers/InboundInboxWorker.ts` | inserted, body, found, row, now, ... |
| `core-back/engine/workers/PeriodicScreeningWorker.ts` | now, alreadyRaised, existing, tx, amlCase, ... |
| `core-back/engine/workers/ReconciliationFollowUp.ts` | deps, ReconciliationFollowUpDeps |
| `core-back/engine/workers/productionRuntime.ts` | verifier.verify, result, credentialSetId |
| `core-back/index.ts` | subscribe, listener, channel |
| `core-back/lib/error/index.ts` | data |
| `core-back/lib/invalidationBus/index.ts` | T, channel, topic, isWildcard, redisListener, ... |
| `core-back/lib/storageEngine/outboxWorkers.ts` | range, runOnce, db, rebuildAttemptReadModels |
| `core-back/test/automation/audit-chain-anchor.test.ts` | sandbox, disableImmutable, table, worker, sandbox, ... |
| `core-back/test/automation/expiry-housekeeping.test.ts` | overrides, worker |
| `core-back/test/automation/expiry-notice.test.ts` | clock, worker, overrides |
| `core-back/test/automation/join-request-expiry.test.ts` | overrides, worker |
| `core-back/test/automation/journal-partition.test.ts` | worker, T, cases, worker.ensure, worker, ... |
| `core-back/test/automation/platform-monitor.test.ts` | $transaction |
| `core-back/test/automation/reconciliation-follow-up.test.ts` | id, caseOf |
| `core-back/test/automation/refund-inquiry.test.ts` | $queryRawUnsafe |
| `core-back/test/automation/regulatory-reports.test.ts` | deadline, extra, now, loadHolidays, ruleIds, ... |
| `core-back/test/automation/stale-unknown-attempts.test.ts` | Harness |
| `core-back/test/automation/statement-schedule.test.ts` | clock, clock |
| `core-back/test/background-jobs.test.ts` | id, jobRow, enqueueJob, refId, overrides, ... |
| `core-back/test/callback-inbound-handler.test.ts` | row, tick, worker, calls, verifyCallback, ... |
| `core-back/test/compliance-input-validation.test.ts` | validate, walletId |
| `core-back/test/edge-cases/catalog-140.test.ts` | AttemptGuardPipeline, guard, insert, queried, select, ... |
| `core-back/test/edge-cases/helpers.ts` | options, args, CallbackChannel, nextId, role, ... |
| `core-back/test/engine/checkout-slot-composition.test.ts` | pipelineFor, fixture |
| `core-back/test/engine/engine-hardening.test.ts` | toString, toString |
| `core-back/test/engine/ledger.test.ts` | journalEntry.findFirst |
| `core-back/test/engine/suspense-settlement.test.ts` | args, journalEntry.findFirst, glAccount.findUnique, args |
| `core-back/test/engine/transform-pipeline.test.ts` | now, now, randomUuid |
| `core-back/test/expiry-sweeper-aml.test.ts` | queryRows, worker, createWorker, db, calls, ... |
| `core-back/test/expiry-sweeper-point-of-no-return.test.ts` | releases, onExecute, options, queryRows, createWorker, ... |
| `core-back/test/hardening-gap-regressions.test.ts` | state, calls, claimDb, db |
| `core-back/test/helpers/backgroundJobFake.ts` | findRow, value, findFirst, args, output, ... |
| `core-back/test/helpers/fakeCheckpointDb.ts` | post, createFakeCheckpointDb, db, shard, statements, ... |
| `core-back/test/helpers/fakeRepositories.ts` | key, state, createScreeningRepositories, createFakeRepositories, overrides, ... |
| `core-back/test/helpers/guardsFake.ts` | tx, existingAttempt, overrides, repositories, overrides, ... |
| `core-back/test/helpers/retentionFake.ts` | platformSetting, RetentionFake, glAccount, createRetentionFake, setConfigCalls, ... |
| `core-back/test/notifications-and-gl-accounts.test.ts` | worker, runWorker, db, repositories, updates, ... |
| `core-back/test/runtime/production-adapters.test.ts` | lockSlot, applySlotUpdate, phase, createFakeClient, cryptoProfile.findUnique, ... |
| `core-back/test/runtime/rotating-refresh-token.test.ts` | client, buildClient, store, updates, options |
| `core-back/test/security-regressions/c2-mfa.test.ts` | expectCode, code, error, status, promise |
| `core-back/test/security-regressions/commerce-status-enforcement.test.ts` | pipelineFor, fixture, status |
| `core-back/test/security-regressions/h8-webhook.test.ts` | client, extra, mkVerifier, algorithm, channel, ... |
| `core-back/test/security-regressions/m4-idempotency.test.ts` | f, pipelineOf |
| `core-back/test/security-regressions/review-2026-11-16.test.ts` | verifier, callbackVerifier, attempt, options, client |
| `core-back/test/storage-engine/helpers/db.ts` | AuditSandbox |
| `core-back/test/storage-engine/performance/ledger-query-pruning-and-accuracy.test.ts` | update, args, row, explain, sql, ... |
| `external-call::dep:ipaddr.js` | ipaddr.js |

## Connected Communities

- **test +225 dirs** (74 cross-edges)
- **test +67 dirs** (28 cross-edges)
- **test +36 dirs** (24 cross-edges)
- **e2e/admin +191 dirs** (21 cross-edges)
- **engine/ledger +13 dirs** (21 cross-edges)
- **test +39 dirs** (16 cross-edges)
- **test · fakeTable** (11 cross-edges)
- **components/search +30 dirs** (7 cross-edges)
- **api/internal +70 dirs** (7 cross-edges)
- **engine/apiConsumer +1 dirs · validateFinalUrl** (6 cross-edges)
- **components/JsonPatchDiff +3 dirs** (5 cross-edges)
- **tools/parity +25 dirs** (5 cross-edges)
- **engine/db +3 dirs · model** (5 cross-edges)
- **engine/guards +2 dirs** (5 cross-edges)
- **engine/db +3 dirs · handleAttempt** (4 cross-edges)
- **engine/guards · nameSimilarity** (4 cross-edges)
- **test/engine +8 dirs** (4 cross-edges)
- **builders/model +87 dirs** (4 cross-edges)
- **builders/model +20 dirs** (4 cross-edges)
- **components/guide +52 dirs** (3 cross-edges)
- **api/protected +17 dirs** (3 cross-edges)
- **engine/crypto +2 dirs** (3 cross-edges)
- **test +14 dirs** (3 cross-edges)
- **test/engine +11 dirs** (3 cross-edges)
- **test +4 dirs · create** (2 cross-edges)
- **. +9 dirs** (2 cross-edges)
- **engine/runtime · routeToSuspense** (2 cross-edges)
- **engine/apiConsumer +7 dirs** (2 cross-edges)
- **engine/apiConsumer +2 dirs** (2 cross-edges)
- **test/helpers +3 dirs** (2 cross-edges)
- **engine/runtime · runProbeCheck** (2 cross-edges)
- **storageEngine +10 dirs** (2 cross-edges)
- **engine/workers +1 dirs · CallbackInboundHandlerDeps** (2 cross-edges)
- **core-back/lib +15 dirs** (2 cross-edges)
- **engine/apiConsumer · inIpv4Range** (2 cross-edges)
- **engine/db +5 dirs · run** (2 cross-edges)
- **engine/db +3 dirs · postSettlementSweeps** (2 cross-edges)
- **platform/components +26 dirs** (2 cross-edges)
- **test · harness** (1 cross-edges)
- **invalidationBus · publish** (1 cross-edges)
- **backup-daemon/test +9 dirs** (1 cross-edges)
- **engine/db +3 dirs · evaluateAmlRules** (1 cross-edges)
- **engine/workers +2 dirs · tick** (1 cross-edges)
- **engine · evaluateCommissionReceivableCei…** (1 cross-edges)
- **engine/runtime · ipInCidr** (1 cross-edges)
- **engine/flow · startOfDayInTimeZone** (1 cross-edges)
- **invalidationBus · emitLocal** (1 cross-edges)
- **tools/parity +11 dirs** (1 cross-edges)
- **engine/compliance · redactAmlPayload** (1 cross-edges)
- **engine/guards · slaDueAt** (1 cross-edges)
- **engine/runtime · getStepsOfFlowPhase** (1 cross-edges)
- **engine · screenMerchant** (1 cross-edges)
- **engine · validate** (1 cross-edges)
- **widgets/engine +2 dirs · applyAttemptEvent** (1 cross-edges)
- **engine/runtime +3 dirs** (1 cross-edges)
- **engine/apiConsumer +1 dirs · requestToken** (1 cross-edges)
- **engine/governance +1 dirs** (1 cross-edges)
- **. +5 dirs** (1 cross-edges)
- **api/internal · parseFourEyesSetting** (1 cross-edges)
- **test · find** (1 cross-edges)
- **backup-daemon/src +33 dirs** (1 cross-edges)
- **engine/guards · merchantScreeningSubjects** (1 cross-edges)
- **api/internal +1 dirs · redactedBodyPreview** (1 cross-edges)
- **test/helpers · evaluateCondition** (1 cross-edges)
- **test · createFakeDb** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-2912")
explore(operation:"context", task:"understand test/automation +27 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
