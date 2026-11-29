---
name: gortex-backup-daemon-src-33-dirs
description: "Work in the backup-daemon/src +33 dirs area — 1645 symbols across 63 files (85% cohesion)"
---

# backup-daemon/src +33 dirs

1645 symbols | 63 files | 85% cohesion

## When to Use

Use this skill when working on files in:
- ``
- `admin-front/src/components/gateway-wizard/StepStatusRules.tsx`
- `admin-front/src/components/guide/MarkdownView.tsx`
- `admin-front/src/components/guide/SafeguardDialog.tsx`
- `admin-front/src/components/guide/useSafeguard.ts`
- `admin-front/src/content/guide/index.ts`
- `admin-front/src/pages/academy/lab.tsx`
- `admin-front/src/pages/guide/cards.tsx`
- `admin-front/src/pages/guide/glossary.tsx`
- `admin-front/src/pages/sandbox/fake-rails/index.tsx`
- `backend-rs/crates/pg-flow-engine/src/ports.rs`
- `backend-rs/crates/pg-flow-engine/tests/support/mod.rs`
- `backend-rs/tools/parity/edge-launcher.ts`
- `checkout-front/src/pages/pay/[linkKey]/index.tsx`
- `core-back/api/internal/merchantReportEngine.ts`
- `core-back/engine/apiConsumer/ApiConsumer.ts`
- `core-back/engine/apiConsumer/ConsumerRegistry.ts`
- `core-back/engine/flow/DynamicRailEngine.ts`
- `core-back/engine/flow/StepExecutor.ts`
- `core-back/engine/governance/GovernanceExecution.ts`
- `core-back/engine/reportStudio/assetStorage.ts`
- `core-back/engine/runtime/index.ts`
- `core-back/engine/runtime/platform.ts`
- `core-back/engine/workers/RefundInquiry.ts`
- `core-back/lib/objectStorageSdk/index.ts`
- `core-back/lib/storageEngine/backupControlClient.ts`
- `core-back/lib/webhooks/egress.ts`
- `core-back/test/automation/merchant-webhooks-transport.test.ts`
- `core-back/test/automation/refund-inquiry.test.ts`
- `core-back/test/engine/api-consumer.test.ts`
- `core-back/test/ledger-shard-sequence.test.ts`
- `core-back/test/report-tenant-and-filing-integrity.test.ts`
- `core-back/test/security-regressions/h4-cashout.test.ts`
- `core-back/test/storage-engine/leader-election-pgbouncer.test.ts`
- `deploy/backup-daemon/src/artifactStore.ts`
- `deploy/backup-daemon/src/backupEngine.ts`
- `deploy/backup-daemon/src/catalogMirror.ts`
- `deploy/backup-daemon/src/catalogStore.ts`
- `deploy/backup-daemon/src/commandRunner.ts`
- `deploy/backup-daemon/src/config.ts`
- `deploy/backup-daemon/src/cryptoEnvelope.ts`
- `deploy/backup-daemon/src/logicalDump.ts`
- `deploy/backup-daemon/src/objectStorageBackup.ts`
- `deploy/backup-daemon/src/pgNativeEngine.ts`
- `deploy/backup-daemon/src/pgTools.ts`
- `deploy/backup-daemon/src/repository.ts`
- `deploy/backup-daemon/src/restoreDrillRunner.ts`
- `deploy/backup-daemon/src/util.ts`
- `deploy/backup-daemon/src/walArchive.ts`
- `deploy/backup-daemon/src/walFetchCli.ts`
- `deploy/backup-daemon/src/walNames.ts`
- `deploy/backup-daemon/test/backupEngine.test.ts`
- `deploy/backup-daemon/test/cryptoEnvelope.test.ts`
- `deploy/backup-daemon/test/helpers.ts`
- `deploy/backup-daemon/test/live-pg18-pitr.test.ts`
- `deploy/backup-daemon/test/pgNativeEngine.test.ts`
- `deploy/backup-daemon/test/wal.test.ts`
- `deploy/stress/probes.ts`
- `deploy/test-matrix/stressWorkload.ts`
- `deploy/test/objectStorageDeploy.test.ts`
- `merchant-back/test/security-regressions.test.ts`
- `merchant-front/src/lib/reportEngineSdk/components/ReportPagedPreviewSurface.tsx`
- `tests/unit/global-search.test.ts`

## Key Files

| File | Symbols |
|------|---------|
| `` | catch, finally, then, at |
| `admin-front/src/components/gateway-wizard/StepStatusRules.tsx` | amount, scaled, roundingMode, pipelineConfig, rounded, ... |
| `admin-front/src/components/guide/MarkdownView.tsx` | openReferencePreview, escaped, unique, md, books, ... |
| `admin-front/src/components/guide/SafeguardDialog.tsx` | index, cards, resolveSafeguard, card, next, ... |
| `admin-front/src/components/guide/useSafeguard.ts` | value, current, resolveSafeguard, useSafeguardState |
| `admin-front/src/content/guide/index.ts` | Term, loadGlossary, loadErrorCodes, QuickAnswer, ErrorCode, ... |
| `admin-front/src/pages/academy/lab.tsx` | parentModule, t, AdminAcademyLabPage.setup, loading, result, ... |
| `admin-front/src/pages/guide/cards.tsx` | selected, filtered, risk, loading, AdminGuideCardsPage.setup, ... |
| `admin-front/src/pages/guide/glossary.tsx` | copyTermLink, selected, related, query, filtered, ... |
| `admin-front/src/pages/sandbox/fake-rails/index.tsx` | onClick, onClick, onClick |
| `backend-rs/crates/pg-flow-engine/src/ports.rs` | ReconciliationScheduler |
| `backend-rs/crates/pg-flow-engine/tests/support/mod.rs` | RecordingReconciliation, schedule, adjustment_id, attempt_id, calls |
| `backend-rs/tools/parity/edge-launcher.ts` | exited, handle.stop, killProcessTree, timeout, handle, ... |
| `checkout-front/src/pages/pay/[linkKey]/index.tsx` | refreshAttemptFromInspector, current |
| `core-back/api/internal/merchantReportEngine.ts` | merchantScope.onViolation, info |
| `core-back/engine/apiConsumer/ApiConsumer.ts` | scheduleRefresh, stop, hostname, jittered, defaultDnsLookup, ... |
| `core-back/engine/apiConsumer/ConsumerRegistry.ts` | close, ConsumerRegistry, mapKey, cached, stopAll, ... |
| `core-back/engine/flow/DynamicRailEngine.ts` | ReconciliationScheduler |
| `core-back/engine/flow/StepExecutor.ts` | defaultLookup, hostname |
| `core-back/engine/governance/GovernanceExecution.ts` | ReconciliationSchedulerLike |
| `core-back/engine/reportStudio/assetStorage.ts` | storageObjectId, discardAssetBundle |
| `core-back/engine/runtime/index.ts` | db, getPlatformRuntimeAsync |
| `core-back/engine/runtime/platform.ts` | ledgerPoster, refundScheduler, vault, reportingCipher, engine, ... |
| `core-back/engine/workers/RefundInquiry.ts` | store, maxAttempts, clock, options, logger, ... |
| `core-back/lib/objectStorageSdk/index.ts` | workerClient.runGcBatch, purgedObjectIds, claim, candidates, claimed, ... |
| `core-back/lib/storageEngine/backupControlClient.ts` | BackupKind, BackupTarget |
| `core-back/lib/webhooks/egress.ts` | resolvePinnedAddress, defaultResolver, host, message, options, ... |
| `core-back/test/automation/merchant-webhooks-transport.test.ts` | mixed.resolver, empty.resolver, resolver, failing.resolver, resolver, ... |
| `core-back/test/automation/refund-inquiry.test.ts` | reconciliationScheduler.clock, scheduler.clock |
| `core-back/test/engine/api-consumer.test.ts` | dnsLookup |
| `core-back/test/ledger-shard-sequence.test.ts` | lockAttempt, account, shardId |
| `core-back/test/report-tenant-and-filing-integrity.test.ts` | work, refused |
| `core-back/test/security-regressions/h4-cashout.test.ts` | failure, promise |
| `core-back/test/storage-engine/leader-election-pgbouncer.test.ts` | reachable, timeoutMs, waitForPort, deadline, port |
| `deploy/backup-daemon/src/artifactStore.ts` | stores, list, getFile, data, results, ... |
| `deploy/backup-daemon/src/backupEngine.ts` | buildWalGArchiveStatusCommand, target, buildWalGPruneCommand, id, dumpPath, ... |
| `deploy/backup-daemon/src/catalogMirror.ts` | envelope, catalogJson, payload, store, upload, ... |
| `deploy/backup-daemon/src/catalogStore.ts` | path, options, defaultCatalogFileSystem.mkdir |
| `deploy/backup-daemon/src/commandRunner.ts` | CommandResult |
| `deploy/backup-daemon/src/config.ts` | config, auditEndpoint, clusterTopology, isAuditDedicatedCluster, isAuditConfigured, ... |
| `deploy/backup-daemon/src/cryptoEnvelope.ts` | master, encrypt, callback, _encoding, _final, ... |
| `deploy/backup-daemon/src/logicalDump.ts` | constructor, runner, master, backupId, result, ... |
| `deploy/backup-daemon/src/objectStorageBackup.ts` | config, buildObjectStorageManifest, verified, ObjectStorageSyncResult, manifestBuffer, ... |
| `deploy/backup-daemon/src/pgNativeEngine.ts` | source, entry, runs, manifestKey, wal, ... |
| `deploy/backup-daemon/src/pgTools.ts` | command, audit, PgEndpoint, outputFile, dumpFile, ... |
| `deploy/backup-daemon/src/repository.ts` | options, key, stores, source, config, ... |
| `deploy/backup-daemon/src/restoreDrillRunner.ts` | journalLineCount, scratch, initdb, present, targetTime, ... |
| `deploy/backup-daemon/src/util.ts` | data, tempSibling, kind, error, sleep, ... |
| `deploy/backup-daemon/src/walArchive.ts` | repository, running, error, options, declaredLength, ... |
| `deploy/backup-daemon/src/walFetchCli.ts` | destination, error, master, partial, key, ... |
| `deploy/backup-daemon/src/walNames.ts` | segmentBytes, isWalSegmentName, name, bytes, WalTarget, ... |
| `deploy/backup-daemon/test/backupEngine.test.ts` | getPolicy |
| `deploy/backup-daemon/test/cryptoEnvelope.test.ts` | options, context, target, dir, file, ... |
| `deploy/backup-daemon/test/helpers.ts` | mkdir, health, recover, restoreLogical, constructor, ... |
| `deploy/backup-daemon/test/live-pg18-pitr.test.ts` | sql, asAudit, database |
| `deploy/backup-daemon/test/pgNativeEngine.test.ts` | garbage.clock, down.clock, engine.clock, skewed.clock, engine.clock |
| `deploy/backup-daemon/test/wal.test.ts` | archive.clock |
| `deploy/stress/probes.ts` | ProbeSummary, ProbeHandle |
| `deploy/test-matrix/stressWorkload.ts` | node, key, inSteady, fire, promise, ... |
| `deploy/test/objectStorageDeploy.test.ts` | fakePsql, input, activeRow, rows |
| `merchant-back/test/security-regressions.test.ts` | put, website |
| `merchant-front/src/lib/reportEngineSdk/components/ReportPagedPreviewSurface.tsx` | printClientSideVectorPdf, printWindow, printCopy, win, printCopy, ... |
| `tests/unit/global-search.test.ts` | access |

## Connected Communities

- **test +225 dirs** (110 cross-edges)
- **builders/model +87 dirs** (54 cross-edges)
- **components/guide +52 dirs** (22 cross-edges)
- **test +39 dirs** (20 cross-edges)
- **e2e/admin +191 dirs** (15 cross-edges)
- **tools/parity +25 dirs** (9 cross-edges)
- **backup-daemon/src +2 dirs · putFile** (7 cross-edges)
- **tools/parity +11 dirs** (6 cross-edges)
- **test +67 dirs** (6 cross-edges)
- **core-back/lib +15 dirs** (6 cross-edges)
- **backup-daemon/src +2 dirs · CatalogStore** (5 cross-edges)
- **components/search +30 dirs** (5 cross-edges)
- **test +36 dirs** (4 cross-edges)
- **. +10 dirs** (4 cross-edges)
- **platform/components +26 dirs** (4 cross-edges)
- **builders/model +20 dirs** (4 cross-edges)
- **components/academy +2 dirs · AdminAcademyPage.setup** (3 cross-edges)
- **test/automation +27 dirs** (3 cross-edges)
- **components/academy +2 dirs · once** (3 cross-edges)
- **backup-daemon/src · archiveLagBytes** (2 cross-edges)
- **. +9 dirs** (2 cross-edges)
- **backup-daemon-rs/src +79 dirs** (2 cross-edges)
- **objectStorageSdk +5 dirs** (2 cross-edges)
- **tools/parity · waitForHealth** (2 cross-edges)
- **components/guide · createMarkdown** (2 cross-edges)
- **content/guide · slugifyHeading** (1 cross-edges)
- **compliance/reporting +6 dirs** (1 cross-edges)
- **backup-daemon/test · tempDir** (1 cross-edges)
- **backup-daemon/src · full** (1 cross-edges)
- **backup-daemon/src · walk** (1 cross-edges)
- **test-matrix · initiate** (1 cross-edges)
- **engine/apiConsumer +2 dirs** (1 cross-edges)
- **test/storage-engine +5 dirs · end** (1 cross-edges)
- **api/internal +70 dirs** (1 cross-edges)
- **backup-daemon/src · walSegmentName** (1 cross-edges)
- **engine/workers +15 dirs** (1 cross-edges)
- **engine/apiConsumer +1 dirs · requestToken** (1 cross-edges)
- **engine/ledger +13 dirs** (1 cross-edges)
- **features/academy +4 dirs** (1 cross-edges)
- **engine/workers · createRefundInquiryJobHandler** (1 cross-edges)
- **test/engine +11 dirs** (1 cross-edges)
- **api +3 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-3176")
explore(operation:"context", task:"understand backup-daemon/src +33 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
