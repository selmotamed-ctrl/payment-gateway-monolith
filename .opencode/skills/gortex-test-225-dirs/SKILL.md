---
name: gortex-test-225-dirs
description: "Work in the test +225 dirs area — 5917 symbols across 480 files (72% cohesion)"
---

# test +225 dirs

5917 symbols | 480 files | 72% cohesion

## When to Use

Use this skill when working on files in:
- ``
- `admin-back/api/middleware/authorityGuard.ts`
- `admin-back/api/protected/academy.ts`
- `admin-back/lib/coreInternalClient.ts`
- `admin-back/lib/requestLogger/index.ts`
- `admin-back/lib/security/index.ts`
- `admin-back/test/backups.test.ts`
- `admin-back/test/core-internal-client.test.ts`
- `admin-back/test/report-engine-route-order.test.ts`
- `admin-front/scripts/extract-guide-content.ts`
- `admin-front/src/components/AuditChangeChips.tsx`
- `admin-front/src/components/academy/ModuleList.tsx`
- `admin-front/src/components/academy/TeamTable.tsx`
- `admin-front/src/components/academy/TrackCard.tsx`
- `admin-front/src/components/academy/exam/ExamBriefing.tsx`
- `admin-front/src/components/academy/exam/ExamResult.tsx`
- `admin-front/src/components/academy/exam/ExamRunner.tsx`
- `admin-front/src/components/academy/lab/ChecklistTask.tsx`
- `admin-front/src/components/academy/lab/ChoiceTask.tsx`
- `admin-front/src/components/academy/lab/LabResult.tsx`
- `admin-front/src/components/academy/lab/LabRunner.tsx`
- `admin-front/src/components/academy/lab/MultiTask.tsx`
- `admin-front/src/components/academy/lab/NumericTask.tsx`
- `admin-front/src/components/academy/lab/OrderTask.tsx`
- `admin-front/src/components/academy/lab/PanelView.tsx`
- `admin-front/src/components/academy/labScoring.ts`
- `admin-front/src/components/academy/nextStep.ts`
- `admin-front/src/components/academy/readingOpened.ts`
- `admin-front/src/components/academy/ui/AcademyNav.tsx`
- `admin-front/src/components/academy/ui/Callout.tsx`
- `admin-front/src/components/academy/useAcademyProgress.ts`
- `admin-front/src/components/builders/ChipListInput.tsx`
- `admin-front/src/components/builders/KeyValueSummary.tsx`
- `admin-front/src/components/builders/ParserConfigBuilder.tsx`
- `admin-front/src/components/builders/PlatformSettingTypedEditor.tsx`
- `admin-front/src/components/builders/model/amlRules.ts`
- `admin-front/src/components/builders/model/apiError.ts`
- `admin-front/src/components/builders/model/assets.ts`
- `admin-front/src/components/builders/model/jsonTree.ts`
- `admin-front/src/components/builders/model/parserConfig.ts`
- `admin-front/src/components/builders/model/routeScope.ts`
- `admin-front/src/components/builders/model/settingsSchemas.ts`
- `admin-front/src/components/builders/model/settingsSearch.ts`
- `admin-front/src/components/builders/model/templateVariables.ts`
- `admin-front/src/components/gateway-wizard/StepBar.tsx`
- `admin-front/src/components/gateway-wizard/StepClientAction.tsx`
- `admin-front/src/components/gateway-wizard/StepCryptoProfile.tsx`
- `admin-front/src/components/gateway-wizard/StepCustomerCatalog.tsx`
- `admin-front/src/components/gateway-wizard/StepEnvironments.tsx`
- `admin-front/src/components/gateway-wizard/StepIdentity.tsx`
- `admin-front/src/components/gateway-wizard/StepSimulator.tsx`
- `admin-front/src/components/gateway-wizard/StepStatusRules.tsx`
- `admin-front/src/components/gateway-wizard/types.ts`
- `admin-front/src/components/guide/ArticleToc.tsx`
- `admin-front/src/components/guide/BookCard.tsx`
- `admin-front/src/components/guide/ContextHelpDrawer.tsx`
- `admin-front/src/components/guide/GuideMarkdown.tsx`
- `admin-front/src/components/guide/GuideSearch.ts`
- `admin-front/src/components/guide/GuideSearchPalette.tsx`
- `admin-front/src/components/guide/ReadingPath.tsx`
- `admin-front/src/components/guide/StuckPanel.tsx`
- `admin-front/src/components/guide/parts/CryptoSignatureLab.tsx`
- `admin-front/src/components/guide/transform.ts`
- `admin-front/src/components/guide/useContextHelp.ts`
- `admin-front/src/components/guide/useGuideProgress.ts`
- `admin-front/src/components/guide/useGuideSearchPalette.ts`
- `admin-front/src/components/guide/widgets/engine/attemptStates.ts`
- `admin-front/src/components/guide/widgets/engine/crypto.ts`
- `admin-front/src/components/guide/widgets/engine/visibleRails.ts`
- `admin-front/src/components/guide/widgets/useGuideLocale.ts`
- `admin-front/src/components/ledger/AccountLinesTable.tsx`
- `admin-front/src/components/ledger/GlAccountDrawer.tsx`
- `admin-front/src/components/ledger/format.ts`
- `admin-front/src/components/reports/ReportDiagnosticsPanel.tsx`
- `admin-front/src/components/search/GlobalSearchPalette.tsx`
- `admin-front/src/components/search/SearchResultRow.tsx`
- `admin-front/src/components/search/api.ts`
- `admin-front/src/components/search/highlight.ts`
- `admin-front/src/components/search/localCommands.ts`
- `admin-front/src/components/search/types.ts`
- `admin-front/src/content/academy/apiTypes.ts`
- `admin-front/src/content/guide/index.ts`
- `admin-front/src/features/ActionsList/index.tsx`
- `admin-front/src/features/AuthoritiesPicker/index.tsx`
- `admin-front/src/layouts/default.tsx`
- `admin-front/src/layouts/sections.tsx`
- `admin-front/src/lib/reportEngineSdk/components/ReportChartRenderer.ts`
- `admin-front/src/lib/reportEngineSdk/components/ReportVectorDrawRenderer.tsx`
- `admin-front/src/lib/reportEngineSdk/render/reportHtmlRenderer.ts`
- `admin-front/src/lib/reportEngineSdk/types/normalizeReportSpec.ts`
- `admin-front/src/lib/reportEngineSdk/types/reportSpec.ts`
- `admin-front/src/pages/academy/exam.tsx`
- `admin-front/src/pages/academy/help.tsx`
- `admin-front/src/pages/academy/lesson.tsx`
- `admin-front/src/pages/academy/team.tsx`
- `admin-front/src/pages/academy/track.tsx`
- `admin-front/src/pages/aml/cases/severityInputs.ts`
- `admin-front/src/pages/aml/reporting-studio/index.tsx`
- `admin-front/src/pages/aml/screenings/listVersions.ts`
- `admin-front/src/pages/applications/applicationActions.ts`
- `admin-front/src/pages/approvals/index.tsx`
- `admin-front/src/pages/credential-sets/components/EntriesEditor.tsx`
- `admin-front/src/pages/credential-sets/index.tsx`
- `admin-front/src/pages/dashboard/index.tsx`
- `admin-front/src/pages/disputes/evidenceModel.ts`
- `admin-front/src/pages/finance/liquidity/routeCaps.ts`
- `admin-front/src/pages/finance/pricing/commissionTiers.ts`
- `admin-front/src/pages/finance/profitability/index.tsx`
- `admin-front/src/pages/gateways/ai-import/index.tsx`
- `admin-front/src/pages/gateways/components/GatewayHealthDrawer.tsx`
- `admin-front/src/pages/gateways/healthModel.ts`
- `admin-front/src/pages/gateways/wizard/[id].tsx`
- `admin-front/src/pages/guide/article.tsx`
- `admin-front/src/pages/guide/book.tsx`
- `admin-front/src/pages/guide/edge-cases.tsx`
- `admin-front/src/pages/guide/index.tsx`
- `admin-front/src/pages/guide/playbook.tsx`
- `admin-front/src/pages/guide/tools.tsx`
- `admin-front/src/pages/incidents/index.tsx`
- `admin-front/src/pages/join-requests/[id].tsx`
- `admin-front/src/pages/join-requests/index.tsx`
- `admin-front/src/pages/merchants/[id].tsx`
- `admin-front/src/pages/merchants/approvalPayload.ts`
- `admin-front/src/pages/merchants/components/ApplicationDetailDrawer.tsx`
- `admin-front/src/pages/merchants/components/ApplicationPolicyModal.tsx`
- `admin-front/src/pages/merchants/components/RevalidationModal.tsx`
- `admin-front/src/pages/merchants/components/commerceBits.tsx`
- `admin-front/src/pages/operator-cases/[id].tsx`
- `admin-front/src/pages/operator-cases/index.tsx`
- `admin-front/src/pages/rails/index.tsx`
- `admin-front/src/pages/reconciliation/index.tsx`
- `admin-front/src/pages/reports/catalog/index.tsx`
- `admin-front/src/pages/reports/chrome/index.tsx`
- `admin-front/src/pages/reports/studio/index.tsx`
- `admin-front/src/pages/routes/index.tsx`
- `admin-front/src/pages/settings/checkout-help/index.tsx`
- `admin-front/src/pages/settings/platform/components/NewSettingDrawer.tsx`
- `admin-front/src/pages/settings/platform/components/NotificationTemplatesTab.tsx`
- `admin-front/src/pages/settings/platform/components/SettingDetailDrawer.tsx`
- `admin-front/src/pages/settings/platform/components/SettingsHealthStrip.tsx`
- `admin-front/src/pages/settings/platform/components/SettingsSectionNav.tsx`
- `admin-front/src/pages/settings/platform/index.tsx`
- `admin-front/src/pages/system/jobs-outbox/index.tsx`
- `admin-front/src/pages/system/object-storage/index.tsx`
- `admin-front/src/pages/transactions/components/InboundEventDrawer.tsx`
- `admin-front/src/pages/transactions/components/PayloadRows.tsx`
- `admin-front/src/pages/transactions/payloadRows.ts`
- `admin-front/src/pages/users/[id].tsx`
- `admin-front/src/plugins/localization/index.ts`
- `admin-front/src/state/user/index.ts`
- `admin-front/src/uiConfig.tsx`
- `admin-front/src/utils/arabic.ts`
- `admin-front/src/utils/auditSummary.ts`
- `admin-front/src/utils/authorities.ts`
- `admin-front/src/utils/backupsGuard.ts`
- `admin-front/src/utils/common/index.ts`
- `admin-front/src/utils/errors/extractor/index.ts`
- `admin-front/src/utils/reports/diagnostics.ts`
- `admin-front/src/utils/rks/index.ts`
- `admin-front/src/utils/xlsx/tableHeadersToXlsxHeaders.ts`
- `admin-front/src/utils/xlsx/templateDownload.ts`
- `backend-rs/tools/codegen/lib/emit.ts`
- `backend-rs/tools/codegen/lib/prisma.ts`
- `backend-rs/tools/golden/generate.ts`
- `backend-rs/tools/parity/edge-launcher.ts`
- `backend-rs/tools/parity/fixtures.ts`
- `backend-rs/tools/parity/normalize.ts`
- `backend-rs/tools/parity/parity-md.ts`
- `backend-rs/tools/parity/replay.ts`
- `backend-rs/tools/route-inventory/index.ts`
- `backend-rs/tools/seed-snapshot/gen.ts`
- `checkout-back/lib/coreInternalClient.ts`
- `checkout-back/lib/requestLogger/index.ts`
- `checkout-back/lib/security/index.ts`
- `checkout-back/test/core-internal-client.test.ts`
- `checkout-back/test/helpers/core.ts`
- `checkout-back/test/helpers/upstream.ts`
- `checkout-front/src/utils/arabic.ts`
- `checkout-front/src/utils/common/index.ts`
- `checkout-front/src/utils/rks/index.ts`
- `checkout-front/src/utils/security/embedPolicy.ts`
- `companion-app/scripts/build-bundle.ts`
- `companion-app/src/content/store.ts`
- `companion-app/src/features/academy/labScoring.ts`
- `companion-app/src/features/academy/progress.ts`
- `companion-app/src/features/tools/engine/attemptStates.ts`
- `companion-app/src/features/tools/engine/crypto.ts`
- `companion-app/src/features/tools/engine/visibleRails.ts`
- `companion-app/src/lib/data.ts`
- `companion-app/src/lib/markdown.ts`
- `companion-app/tests/content.test.ts`
- `companion-app/tests/helpers.ts`
- `core-back/api/internal/admin.ts`
- `core-back/api/internal/adminOperations.ts`
- `core-back/api/internal/adminReportEngine.ts`
- `core-back/api/internal/backups.ts`
- `core-back/api/internal/checkout.ts`
- `core-back/api/internal/merchant.ts`
- `core-back/api/internal/merchantReportEngine.ts`
- `core-back/api/internal/sandboxControl.ts`
- `core-back/api/middleware/authDoubleCheck.ts`
- `core-back/engine/academy/catalog.ts`
- `core-back/engine/academy/examEngine.ts`
- `core-back/engine/academy/grading.ts`
- `core-back/engine/academy/progress.ts`
- `core-back/engine/academy/service.ts`
- `core-back/engine/academy/team.ts`
- `core-back/engine/academy/types.ts`
- `core-back/engine/apiConsumer/ApiConsumer.ts`
- `core-back/engine/compliance/incidents.ts`
- `core-back/engine/compliance/reporting/baselineSchemas.ts`
- `core-back/engine/compliance/reporting/types.ts`
- `core-back/engine/compliance/tippingOff.ts`
- `core-back/engine/crypto/CryptoEngine.ts`
- `core-back/engine/db/money.ts`
- `core-back/engine/flow/GoLiveGateValidator.ts`
- `core-back/engine/flow/VisibleRailsResolver.ts`
- `core-back/engine/guards/AmlRuleEngine.ts`
- `core-back/engine/guards/ScreeningProvider.ts`
- `core-back/engine/ledger/LedgerPoster.ts`
- `core-back/engine/reconciliation/StatementIngestor.ts`
- `core-back/engine/reportStudio/assetStorage.ts`
- `core-back/engine/reportStudio/autocompleteProviders.ts`
- `core-back/engine/reportStudio/merchantHostConfig.ts`
- `core-back/engine/reportStudio/paymentGatewayHostConfig.ts`
- `core-back/engine/reportStudio/schemaCatalog.ts`
- `core-back/engine/specImporter/SpecSimulator.ts`
- `core-back/engine/specImporter/specSchema.ts`
- `core-back/engine/specImporter/specValidator.ts`
- `core-back/engine/transforms/TransformPipeline.ts`
- `core-back/engine/webhooks/events.ts`
- `core-back/engine/webhooks/fanout.ts`
- `core-back/engine/workers/KybExpiryWorker.ts`
- `core-back/engine/workers/PlatformMonitorWorker.ts`
- `core-back/engine/workers/backupMonitorChecks.ts`
- `core-back/engine/workers/communicationMonitorChecks.ts`
- `core-back/engine/workers/deadlines/businessTime.ts`
- `core-back/engine/workers/platformMonitorChecks.ts`
- `core-back/engine/workers/workerRuntime.ts`
- `core-back/generated/prisma/internal/prismaNamespace.ts`
- `core-back/lib/approvalQueue.ts`
- `core-back/lib/auth/confidentialAccess.ts`
- `core-back/lib/auth/index.ts`
- `core-back/lib/communication/settingsWrite.ts`
- `core-back/lib/db/connectionConfig.ts`
- `core-back/lib/db/waitBudgets.ts`
- `core-back/lib/docx/regulatoryDocx.ts`
- `core-back/lib/globalSearch.ts`
- `core-back/lib/joinRequestOnboarding.ts`
- `core-back/lib/kybReview.ts`
- `core-back/lib/merchantOps.ts`
- `core-back/lib/objectStorageSdk/holderRegistry.ts`
- `core-back/lib/objectStorageSdk/index.ts`
- `core-back/lib/objectStorageSdk/types.ts`
- `core-back/lib/rawBody/index.ts`
- `core-back/lib/reportEngineSdk/compiler/InputFormZodCompiler.ts`
- `core-back/lib/reportEngineSdk/compiler/TransformPipelineExecutor.ts`
- `core-back/lib/reportEngineSdk/index.ts`
- `core-back/lib/reportEngineSdk/migrations/buildMigrationPrompt.ts`
- `core-back/lib/reportEngineSdk/preview/MockReportBundleBuilder.ts`
- `core-back/lib/reportEngineSdk/runtime/PostgresReadOnlyExecutor.ts`
- `core-back/lib/reportEngineSdk/specHash.ts`
- `core-back/lib/reportEngineSdk/transcript/ReportTranscriptBuilder.ts`
- `core-back/lib/reportEngineSdk/transcript/reportableModels.ts`
- `core-back/lib/reportEngineSdk/types/hostConfig.ts`
- `core-back/lib/reportEngineSdk/types/normalizeReportSpec.ts`
- `core-back/lib/reportEngineSdk/verifier/AssetBundleValidator.ts`
- `core-back/lib/reportEngineSdk/verifier/MerchantScopeValidator.ts`
- `core-back/lib/reportEngineSdk/verifier/ReportDryRunSimulator.ts`
- `core-back/lib/search/engine.ts`
- `core-back/lib/search/types.ts`
- `core-back/lib/storageEngine/auditAndLogAdapters.ts`
- `core-back/lib/storageEngine/index.ts`
- `core-back/lib/storageEngine/ledgerShardWriter.ts`
- `core-back/lib/storageEngine/outboxWorkers.ts`
- `core-back/lib/storageEngine/readStoreAdapter.ts`
- `core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts`
- `core-back/lib/storageEngine/uowAdapter.ts`
- `core-back/lib/webhooks/egress.ts`
- `core-back/prisma/client/base.ts`
- `core-back/prisma/seedBlueprints.ts`
- `core-back/prisma/syntheticSeeder/builders.ts`
- `core-back/prisma/syntheticSeeder/context.ts`
- `core-back/prisma/syntheticSeeder/sync/bulkDataWriter.ts`
- `core-back/prisma/syntheticSeeder/sync/fakeRailsBulkSyncClient.ts`
- `core-back/prisma/syntheticSeeder/verify/invariants.ts`
- `core-back/prisma/syntheticSeeder/verify/postSeedAudit.ts`
- `core-back/test/academy-exam-engine.test.ts`
- `core-back/test/academy-progress.test.ts`
- `core-back/test/admin-commerce.test.ts`
- `core-back/test/admin-slice/admin-ledger.test.ts`
- `core-back/test/admin-slice/harness.ts`
- `core-back/test/automation/aml-event-rescreening.test.ts`
- `core-back/test/automation/audit-chain-anchor.test.ts`
- `core-back/test/automation/backup-monitor.test.ts`
- `core-back/test/automation/deadline-worker.test.ts`
- `core-back/test/automation/expiry-notice.test.ts`
- `core-back/test/automation/journal-partition.test.ts`
- `core-back/test/automation/kyb-expiry-cursor.test.ts`
- `core-back/test/automation/outbox-dead-letter.test.ts`
- `core-back/test/automation/platform-monitor.test.ts`
- `core-back/test/automation/runtime-wiring.test.ts`
- `core-back/test/automation/statement-schedule.test.ts`
- `core-back/test/backup-admin/backup-admin-routes.test.ts`
- `core-back/test/blueprint-seed.test.ts`
- `core-back/test/edge-cases/helpers.ts`
- `core-back/test/engine/engine-hardening.test.ts`
- `core-back/test/engine/go-live-gates.test.ts`
- `core-back/test/engine/ledger.test.ts`
- `core-back/test/engine/shard-scaler.test.ts`
- `core-back/test/exhaustive/01-schema/indexes-and-query-plans.test.ts`
- `core-back/test/exhaustive/01-schema/models-and-columns.test.ts`
- `core-back/test/exhaustive/01-schema/unique-and-fk-constraints.test.ts`
- `core-back/test/exhaustive/02-ledger/property-fuzzer-10k.test.ts`
- `core-back/test/exhaustive/03-transforms-crypto/crypto-profiles-and-vault.test.ts`
- `core-back/test/exhaustive/04-rail-engine/_engineHarness.ts`
- `core-back/test/exhaustive/05-api-matrix/list-query-filters-all-27-endpoints.test.ts`
- `core-back/test/exhaustive/06-concurrency/multi-node-workers-skip-locked.test.ts`
- `core-back/test/exhaustive/07-workflows/recon-and-go-live-gates.test.ts`
- `core-back/test/exhaustive/10-seeder-and-deploy/synthetic-seeder-safety-and-audit.test.ts`
- `core-back/test/exhaustive/_dbFactory.ts`
- `core-back/test/exhaustive/_harness.ts`
- `core-back/test/fixtures/otpSpec.ts`
- `core-back/test/helpers/backgroundJobFake.ts`
- `core-back/test/helpers/fakePrisma.ts`
- `core-back/test/helpers/fakeRepositories.ts`
- `core-back/test/helpers/governanceFake.ts`
- `core-back/test/helpers/guardsFake.ts`
- `core-back/test/helpers/retentionFake.ts`
- `core-back/test/helpers/seederFixture.ts`
- `core-back/test/ledger-checkpoint-worker.test.ts`
- `core-back/test/ledger-raw-sql-parity.test.ts`
- `core-back/test/ledger-shard-repair-api.test.ts`
- `core-back/test/ledger-shard-scaling.test.ts`
- `core-back/test/load/ledger-load.ts`
- `core-back/test/merchant-read-scope.test.ts`
- `core-back/test/partition-truncate-guard.test.ts`
- `core-back/test/phase2-ledger-and-governance.test.ts`
- `core-back/test/remediation-high.test.ts`
- `core-back/test/report-tenant-and-filing-integrity.test.ts`
- `core-back/test/reportEngineSdk/MerchantReportApplicationScope.test.ts`
- `core-back/test/reportEngineSdk/PiiAndAccess.test.ts`
- `core-back/test/reportEngineSdk/RouteOrder.test.ts`
- `core-back/test/reportEngineSdk/helpers.ts`
- `core-back/test/reporting-rule-evaluator.test.ts`
- `core-back/test/retention-worker.test.ts`
- `core-back/test/runtime/production-adapters.test.ts`
- `core-back/test/security-regressions/gap-019-020-027-session.test.ts`
- `core-back/test/spec-importer.test.ts`
- `core-back/test/spec-materializer.test.ts`
- `core-back/test/storage-engine/helpers/db.ts`
- `core-back/test/storage-engine/leader-election-pgbouncer.test.ts`
- `core-back/test/storage-engine/log-sink.test.ts`
- `core-back/test/storage-engine/outbox-workers.test.ts`
- `core-back/test/storage-engine/performance/ledger-query-pruning-and-accuracy.test.ts`
- `core-back/test/storage-engine/read-store.test.ts`
- `core-back/test/synthetic-seeder-realism.test.ts`
- `core-back/test/worker-runtime-health.test.ts`
- `deploy/backup-daemon/src/artifactStore.ts`
- `deploy/backup-daemon/src/backupEngine.ts`
- `deploy/backup-daemon/src/catalogStore.ts`
- `deploy/backup-daemon/src/commandRunner.ts`
- `deploy/backup-daemon/src/config.ts`
- `deploy/backup-daemon/src/index.ts`
- `deploy/backup-daemon/src/jobQueue.ts`
- `deploy/backup-daemon/src/objectStorageBackup.ts`
- `deploy/backup-daemon/src/restoreDrillRunner.ts`
- `deploy/backup-daemon/src/scheduler.ts`
- `deploy/backup-daemon/src/server.ts`
- `deploy/backup-daemon/test/commandRunner.test.ts`
- `deploy/backup-daemon/test/jobQueue.test.ts`
- `deploy/backup-daemon/test/lab/two-host.lab.test.ts`
- `deploy/backup-daemon/test/pgNativeEngine.test.ts`
- `deploy/backup-daemon/test/startup.test.ts`
- `deploy/backup-daemon/test/storage.test.ts`
- `deploy/deploy.ts`
- `deploy/lib/configSchema.ts`
- `deploy/lib/pkiManager.ts`
- `deploy/lib/preflight.ts`
- `deploy/lib/selection.ts`
- `deploy/stress/cli.ts`
- `deploy/stress/harness.ts`
- `deploy/stress/probes.ts`
- `deploy/stress/report.ts`
- `deploy/test-matrix/gates.ts`
- `deploy/test-matrix/intensity.ts`
- `deploy/test-matrix/labConfig.ts`
- `deploy/test-matrix/labSecrets.ts`
- `deploy/test-matrix/report.ts`
- `deploy/test-matrix/topologyDerivation.ts`
- `deploy/test/backupReliability.test.ts`
- `deploy/test/objectStorageDeploy.test.ts`
- `deploy/test/pgAppRole.test.ts`
- `external-call::dep:.`
- `external-call::dep:decimal.js`
- `fake-rails-back/api/rails/index.ts`
- `fake-rails-back/api/rails/internalNeomPayRouter.ts`
- `fake-rails-back/api/rails/statementRouter.ts`
- `fake-rails-back/engine/chaos/ChaosEvaluator.ts`
- `fake-rails-back/engine/crypto/FakeCryptoSigner.ts`
- `fake-rails-back/engine/db/index.ts`
- `fake-rails-back/test/accountsAndInspector.test.ts`
- `fake-rails-front/src/forms/FiltersContainer/index.tsx`
- `fake-rails-front/src/pages/chaos-matrix/index.tsx`
- `fake-rails-front/src/pages/dashboard/index.tsx`
- `merchant-back/api/contract.ts`
- `merchant-back/api/protected/applications.ts`
- `merchant-back/api/upload.ts`
- `merchant-back/lib/requestLogger/index.ts`
- `merchant-back/lib/security/index.ts`
- `merchant-back/lib/security/sessionCookie.ts`
- `merchant-back/test/core-contract.test.ts`
- `merchant-back/test/core-internal-client.test.ts`
- `merchant-back/test/report-engine-route-order.test.ts`
- `merchant-front/src/components/guide/GuideMarkdown.tsx`
- `merchant-front/src/content/landing/landingModel.ts`
- `merchant-front/src/features/ActionsList/index.tsx`
- `merchant-front/src/features/AuthoritiesPicker/index.tsx`
- `merchant-front/src/forms/FiltersContainer/index.tsx`
- `merchant-front/src/layouts/sections.tsx`
- `merchant-front/src/lib/reportEngineSdk/components/ReportChartRenderer.ts`
- `merchant-front/src/lib/reportEngineSdk/components/ReportInputForm.tsx`
- `merchant-front/src/lib/reportEngineSdk/components/ReportVectorDrawRenderer.tsx`
- `merchant-front/src/lib/reportEngineSdk/render/reportHtmlRenderer.ts`
- `merchant-front/src/lib/reportEngineSdk/types/normalizeReportSpec.ts`
- `merchant-front/src/lib/reportEngineSdk/utils/inputSections.ts`
- `merchant-front/src/pages/cashouts/index.tsx`
- `merchant-front/src/pages/dashboard/index.tsx`
- `merchant-front/src/pages/developers/tokens/index.tsx`
- `merchant-front/src/pages/guide/developers/index.tsx`
- `merchant-front/src/pages/guide/index.tsx`
- `merchant-front/src/pages/pos/screen/[code].tsx`
- `merchant-front/src/pages/public/landing/index.tsx`
- `merchant-front/src/pages/public/landing/motion.ts`
- `merchant-front/src/pages/reports/chrome/index.tsx`
- `merchant-front/src/pages/reports/index.tsx`
- `merchant-front/src/pages/sandbox/applications/index.tsx`
- `merchant-front/src/pages/team/index.tsx`
- `merchant-front/src/pages/wallets/index.tsx`
- `merchant-front/src/state/sandbox/index.ts`
- `merchant-front/src/state/user/index.ts`
- `merchant-front/src/uiConfig.tsx`
- `merchant-front/src/utils/arabic.ts`
- `merchant-front/src/utils/authorities.ts`
- `merchant-front/src/utils/common/index.ts`
- `merchant-front/src/utils/rks/index.ts`
- `merchant-front/src/utils/security/identityRedirect.ts`
- `merchant-front/src/utils/xlsx/tableHeadersToXlsxHeaders.ts`
- `packages/ui/src/charts/PgStatBarChartCard.tsx`
- `packages/ui/src/charts/PgStatChartCard.tsx`
- `packages/ui/src/data/PgField.tsx`
- `packages/ui/src/data/PgFormChecklist.tsx`
- `packages/ui/src/data/json/JsonDiffViewer.tsx`
- `packages/ui/src/data/json/JsonValueList.tsx`
- `packages/ui/src/data/json/jsonDiffModel.ts`
- `packages/ui/src/data/table/HeaderFooter.tsx`
- `packages/ui/src/data/table/Table.tsx`
- `packages/ui/src/data/table/statusTone.ts`
- `packages/ui/src/data/table/types.ts`
- `packages/ui/src/feedback/PgAlert.tsx`
- `packages/ui/src/inputs/PgApiAutocomplete.tsx`
- `packages/ui/src/inputs/PgCheckbox.tsx`
- `packages/ui/src/inputs/PgFieldShell.tsx`
- `packages/ui/src/inputs/PgFormField.tsx`
- `packages/ui/src/inputs/PgTextField.tsx`
- `packages/ui/src/inputs/PgTextarea.tsx`
- `packages/ui/src/layout/PgShellPrimitives.tsx`
- `packages/ui/src/lib/formRegistry.ts`
- `packages/ui/src/lib/overlayStack.ts`
- `packages/ui/src/lib/rules.ts`
- `packages/ui/src/lib/status.ts`
- `packages/ui/test/data.test.tsx`
- `packages/ui/test/governance.test.ts`
- `scripts/project-design/build.ts`
- `tests/e2e/admin/academy-exam.spec.ts`
- `tests/e2e/admin/academy-live.ts`
- `tests/e2e/admin/table-and-padding-geometry.spec.ts`
- `tests/e2e/admin/wallet-details.spec.ts`
- `tests/unit/builders-route-models.test.ts`
- `tests/unit/ledger-ops-operations.test.ts`

## Key Files

| File | Symbols |
|------|---------|
| `` | values, flatMap, substring, map, forEach, ... |
| `admin-back/api/middleware/authorityGuard.ts` | configuredHints, decodeSegment, requireAuthoritiesByMethod, decodedHeader, segments, ... |
| `admin-back/api/protected/academy.ts` | route handler, route handler, hints, next, request, ... |
| `admin-back/lib/coreInternalClient.ts` | nodes, now, excluded, eligiblePool, halfOpen |
| `admin-back/lib/requestLogger/index.ts` | formatDuration, hasError, ms, status, statusCode, ... |
| `admin-back/lib/security/index.ts` | allowedOrigins, handler, corsAllowList |
| `admin-back/test/backups.test.ts` | close |
| `admin-back/test/core-internal-client.test.ts` | upstreams, closeUpstreams |
| `admin-back/test/report-engine-route-order.test.ts` | RegisteredRoute, registered |
| `admin-front/scripts/extract-guide-content.ts` | parseCardChecklist, value, splitSemicolonList, body |
| `admin-front/src/components/AuditChangeChips.tsx` | AuditChangeChips.setup, props, t, chips |
| `admin-front/src/components/academy/ModuleList.tsx` | ModuleList.setup, props, t, academy |
| `admin-front/src/components/academy/TeamTable.tsx` | head, row, exportCsv, lines, url, ... |
| `admin-front/src/components/academy/TrackCard.tsx` | t, props, TrackFacts.setup |
| `admin-front/src/components/academy/exam/ExamBriefing.tsx` | largest, renderCoverage, bp |
| `admin-front/src/components/academy/exam/ExamResult.tsx` | verdictWord, item, renderItem, index, oid, ... |
| `admin-front/src/components/academy/exam/ExamRunner.tsx` | readDraft, minutes, raw, a, tick, ... |
| `admin-front/src/components/academy/lab/ChecklistTask.tsx` | next, current, toggle, props, ChecklistTask.setup, ... |
| `admin-front/src/components/academy/lab/ChoiceTask.tsx` | props, t, ChoiceTask.setup |
| `admin-front/src/components/academy/lab/LabResult.tsx` | refLink, selected, id, correct, notes, ... |
| `admin-front/src/components/academy/lab/LabRunner.tsx` | focusHeading, i, taskState, next, feedback, ... |
| `admin-front/src/components/academy/lab/MultiTask.tsx` | on, toggle, toggle, id, t, ... |
| `admin-front/src/components/academy/lab/NumericTask.tsx` | t, id, props, id, NumericTask.setup |
| `admin-front/src/components/academy/lab/OrderTask.tsx` | refocus, currentOrder, other, root, task, ... |
| `admin-front/src/components/academy/lab/PanelView.tsx` | choiceTag, text, value, t, out, ... |
| `admin-front/src/components/academy/labScoring.ts` | LabOutcome, hinted, lab, earned, value, ... |
| `admin-front/src/components/academy/nextStep.ts` | TrackStats, track, trackStats, progress |
| `admin-front/src/components/academy/readingOpened.ts` | load, parsed |
| `admin-front/src/components/academy/ui/AcademyNav.tsx` | AcademyNav.setup, props, tabs, t, route |
| `admin-front/src/components/academy/ui/Callout.tsx` | CalloutTone |
| `admin-front/src/components/academy/useAcademyProgress.ts` | labId, labId, lessonId, labBest, lessonDone, ... |
| `admin-front/src/components/builders/ChipListInput.tsx` | toggle, props, OptionChips.setup |
| `admin-front/src/components/builders/KeyValueSummary.tsx` | summaryRowsToItems, translate, t, props, rows, ... |
| `admin-front/src/components/builders/ParserConfigBuilder.tsx` | props, t, ColumnMappingBadges.setup |
| `admin-front/src/components/builders/PlatformSettingTypedEditor.tsx` | value, errorText, setExtras, setValue, props, ... |
| `admin-front/src/components/builders/model/amlRules.ts` | scope, summarizeAmlScope |
| `admin-front/src/components/builders/model/apiError.ts` | layer, detailList, isRecord, key, value, ... |
| `admin-front/src/components/builders/model/assets.ts` | toHex, buffer |
| `admin-front/src/components/builders/model/jsonTree.ts` | deepEqual, rightKeys, label, path, left, ... |
| `admin-front/src/components/builders/model/parserConfig.ts` | form, parserConfig, missing, summarizeColumnMapping, mapped |
| `admin-front/src/components/builders/model/routeScope.ts` | isScopeEmpty, form |
| `admin-front/src/components/builders/model/settingsSchemas.ts` | name, SettingFieldGroup, options, prefix, selectOptions, ... |
| `admin-front/src/components/builders/model/settingsSearch.ts` | filter, row, hint, count, translate, ... |
| `admin-front/src/components/builders/model/templateVariables.ts` | map, template, templates, row, rows, ... |
| `admin-front/src/components/gateway-wizard/StepBar.tsx` | props, StepBar.setup |
| `admin-front/src/components/gateway-wizard/StepClientAction.tsx` | patch, index, errors, validateMustInquire, actions, ... |
| `admin-front/src/components/gateway-wizard/StepCryptoProfile.tsx` | parsed, actions, canonicalize, pairs, fields, ... |
| `admin-front/src/components/gateway-wizard/StepCustomerCatalog.tsx` | rails, patch, patch, rails, updateField, ... |
| `admin-front/src/components/gateway-wizard/StepEnvironments.tsx` | index, updateAuth, patch, updateCredential, updateEnvironment, ... |
| `admin-front/src/components/gateway-wizard/StepIdentity.tsx` | patch, update, WizardStepProps |
| `admin-front/src/components/gateway-wizard/StepSimulator.tsx` | response, e, results, actions, runSuite, ... |
| `admin-front/src/components/gateway-wizard/StepStatusRules.tsx` | errorMaps, updateErrorMap, entry, index, patch, ... |
| `admin-front/src/components/gateway-wizard/types.ts` | WizardCostModel, WizardFlow, WizardCryptoProfile, WizardPollPolicy, emptyDraft, ... |
| `admin-front/src/components/guide/ArticleToc.tsx` | ArticleToc.setup, visible, target, jump, props, ... |
| `admin-front/src/components/guide/BookCard.tsx` | props, BookCard.setup |
| `admin-front/src/components/guide/ContextHelpDrawer.tsx` | currentRouteName, screenSituations, situations, routeName, openFullGuide, ... |
| `admin-front/src/components/guide/GuideMarkdown.tsx` | renderTable, header, body, rows |
| `admin-front/src/components/guide/GuideSearch.ts` | hit, searchableText, termBySlug, title, GuideSearchDocument, ... |
| `admin-front/src/components/guide/GuideSearchPalette.tsx` | renderDocument, isArabic, onKeydown, timer, total, ... |
| `admin-front/src/components/guide/ReadingPath.tsx` | ReadingPath.setup, props |
| `admin-front/src/components/guide/StuckPanel.tsx` | StuckPanel.setup, situations.default, props |
| `admin-front/src/components/guide/parts/CryptoSignatureLab.tsx` | field, sortKeysDeep, hexToBytes, remove, encoding, ... |
| `admin-front/src/components/guide/transform.ts` | parseTransformArgs, result, source, value, key, ... |
| `admin-front/src/components/guide/useContextHelp.ts` | closeContextHelp |
| `admin-front/src/components/guide/useGuideProgress.ts` | existing, value, id, articleId, at, ... |
| `admin-front/src/components/guide/useGuideSearchPalette.ts` | useGuideSearchPalette |
| `admin-front/src/components/guide/widgets/engine/attemptStates.ts` | event, data, reachableStateIds, changed, reachable |
| `admin-front/src/components/guide/widgets/engine/crypto.ts` | input, canonicalStringFor, fields, direction, keys |
| `admin-front/src/components/guide/widgets/engine/visibleRails.ts` | amount, vector, vectorId, baseFailure, passed, ... |
| `admin-front/src/components/guide/widgets/useGuideLocale.ts` | useGuideLocale, isArabic, current, L |
| `admin-front/src/components/ledger/AccountLinesTable.tsx` | columns.Value |
| `admin-front/src/components/ledger/GlAccountDrawer.tsx` | align, body, label, th, currency, ... |
| `admin-front/src/components/ledger/format.ts` | formatDateTime, value, date |
| `admin-front/src/components/reports/ReportDiagnosticsPanel.tsx` | t, errors, rows, props, ReportDiagnosticsPanel.setup, ... |
| `admin-front/src/components/search/GlobalSearchPalette.tsx` | clearDebounce, resultsAvailable, error, normalizedRecordGroups, recentQueries, ... |
| `admin-front/src/components/search/SearchResultRow.tsx` | SearchResultRow.setup, text, props, query, renderHighlightedText |
| `admin-front/src/components/search/api.ts` | cancelPendingGlobalSearch, now, CacheEntry, controller, options, ... |
| `admin-front/src/components/search/highlight.ts` | text, query, escaped, parts, regex, ... |
| `admin-front/src/components/search/localCommands.ts` | searchLocalGuides, limit, searchGuideFn, label, cleanQuery, ... |
| `admin-front/src/components/search/types.ts` | SearchResultGroup, GlobalSearchFetchResult, GlobalSearchResponse |
| `admin-front/src/content/academy/apiTypes.ts` | ExamAnswer, ExamSubmitBody |
| `admin-front/src/content/guide/index.ts` | loadMeta, fallback, Situation, articles, GuideMeta, ... |
| `admin-front/src/features/ActionsList/index.tsx` | default |
| `admin-front/src/features/AuthoritiesPicker/index.tsx` | groupName, newExpanded, props, group, props, ... |
| `admin-front/src/layouts/default.tsx` | default |
| `admin-front/src/layouts/sections.tsx` | Route, Section, t, current, useSections |
| `admin-front/src/lib/reportEngineSdk/components/ReportChartRenderer.ts` | valueAxis, chartKind, delta, isRtl, horizontalBars, ... |
| `admin-front/src/lib/reportEngineSdk/components/ReportVectorDrawRenderer.tsx` | section, params, isRtl, nodesSvg, formatValue, ... |
| `admin-front/src/lib/reportEngineSdk/render/reportHtmlRenderer.ts` | rows, bundle, specLookup, isRtlLocale, colgroup, ... |
| `admin-front/src/lib/reportEngineSdk/types/normalizeReportSpec.ts` | value, normalizeReportSpec, clone, value, asRecord, ... |
| `admin-front/src/lib/reportEngineSdk/types/reportSpec.ts` | ReportDescriptorSpec |
| `admin-front/src/pages/academy/exam.tsx` | payload, startExam, response, error, unwrap, ... |
| `admin-front/src/pages/academy/help.tsx` | drillsSection, shown, drillsSection, selectedId, copyHelpLink, ... |
| `admin-front/src/pages/academy/lesson.tsx` | done, academy, readingTotal, upcoming, lessonId, ... |
| `admin-front/src/pages/academy/team.tsx` | cause, escape, columns, exportTeam, lines, ... |
| `admin-front/src/pages/academy/track.tsx` | badge, body, badgeState, blueprint, isActive, ... |
| `admin-front/src/pages/aml/cases/severityInputs.ts` | text, describeSeverityInputs, SeverityInputsView, value, value, ... |
| `admin-front/src/pages/aml/reporting-studio/index.tsx` | schemasForRule, existing, TemplateBinding, path, format, ... |
| `admin-front/src/pages/aml/screenings/listVersions.ts` | scalar, lists, ListVersionChip, value, listVersionChips, ... |
| `admin-front/src/pages/applications/applicationActions.ts` | text, codes, RailWhitelistMode, unique, mode, ... |
| `admin-front/src/pages/approvals/index.tsx` | payload, response, failedIds, runBulkReject, e, ... |
| `admin-front/src/pages/credential-sets/components/EntriesEditor.tsx` | remove, t, remove, uid, patch, ... |
| `admin-front/src/pages/credential-sets/index.tsx` | searchMerchants, merchantsLoader, text |
| `admin-front/src/pages/dashboard/index.tsx` | volumeChartOption, attemptChartOption |
| `admin-front/src/pages/disputes/evidenceModel.ts` | evidenceDocumentLinks, evidenceJson, raw |
| `admin-front/src/pages/finance/liquidity/routeCaps.ts` | capped, buildCapViews, views, rows |
| `admin-front/src/pages/finance/pricing/commissionTiers.ts` | value, asDecimalText, value, tiersFromApi, list |
| `admin-front/src/pages/finance/profitability/index.tsx` | dayChartOption, rows, rows, railChartOption |
| `admin-front/src/pages/gateways/ai-import/index.tsx` | result, values, entries, renderSummary, renderVectors, ... |
| `admin-front/src/pages/gateways/components/GatewayHealthDrawer.tsx` | rate, loading, footer, health, data, ... |
| `admin-front/src/pages/gateways/healthModel.ts` | DailyVolume, HealthSample, sample, rate, line, ... |
| `admin-front/src/pages/gateways/wizard/[id].tsx` | payload, next, next, base, source, ... |
| `admin-front/src/pages/guide/article.tsx` | text, route, related, copyArticleLink, autoMarked, ... |
| `admin-front/src/pages/guide/book.tsx` | nextBook, readCount, percent, previousBook, AdminGuideBookPage.setup, ... |
| `admin-front/src/pages/guide/edge-cases.tsx` | loading, group, severity, L, copyCaseLink, ... |
| `admin-front/src/pages/guide/index.tsx` | openGuideSearch, myPath, book, totalArticleCount, readArticleCount, ... |
| `admin-front/src/pages/guide/playbook.tsx` | selectedId, situations, filtered, edgeCases, selectedCases, ... |
| `admin-front/src/pages/guide/tools.tsx` | selectedId, selected, route, isArabic, linkCopied, ... |
| `admin-front/src/pages/incidents/index.tsx` | error, createIncident |
| `admin-front/src/pages/join-requests/[id].tsx` | value, jsonRecord |
| `admin-front/src/pages/join-requests/index.tsx` | headers.value, row |
| `admin-front/src/pages/merchants/[id].tsx` | Value |
| `admin-front/src/pages/merchants/approvalPayload.ts` | rows, value, asStringList, ApprovalPayloadRow, value, ... |
| `admin-front/src/pages/merchants/components/ApplicationDetailDrawer.tsx` | runAction, row, render, footer, action |
| `admin-front/src/pages/merchants/components/ApplicationPolicyModal.tsx` | railMode, domainErrors, row, props, submitting, ... |
| `admin-front/src/pages/merchants/components/RevalidationModal.tsx` | cause, submit |
| `admin-front/src/pages/merchants/components/commerceBits.tsx` | t, cell, cell, props, props, ... |
| `admin-front/src/pages/operator-cases/[id].tsx` | value, approvalPayload |
| `admin-front/src/pages/operator-cases/index.tsx` | amount, row, meta, headers.Value, headers.value |
| `admin-front/src/pages/rails/index.tsx` | headers.value, row, value, formatCapabilities |
| `admin-front/src/pages/reconciliation/index.tsx` | row, delimiter, parseCsvPreview, value, onFileChanged, ... |
| `admin-front/src/pages/reports/catalog/index.tsx` | sheets, excelSafe, value, exportExcel |
| `admin-front/src/pages/reports/chrome/index.tsx` | pickFile, files |
| `admin-front/src/pages/reports/studio/index.tsx` | pickFile, files |
| `admin-front/src/pages/routes/index.tsx` | footer, saveRoute, railsResponse, gatewaysPayload, closeRouteEditDialog, ... |
| `admin-front/src/pages/settings/checkout-help/index.tsx` | index, removeFaq |
| `admin-front/src/pages/settings/platform/components/NewSettingDrawer.tsx` | createCustom, key |
| `admin-front/src/pages/settings/platform/components/NotificationTemplatesTab.tsx` | canWrite, loadError, payload, body, confidentiality, ... |
| `admin-front/src/pages/settings/platform/components/SettingDetailDrawer.tsx` | default, entry |
| `admin-front/src/pages/settings/platform/components/SettingsHealthStrip.tsx` | metrics, props, t, Metric, scheduled, ... |
| `admin-front/src/pages/settings/platform/components/SettingsSectionNav.tsx` | id, countFor, t, SettingsSectionNav.setup, select, ... |
| `admin-front/src/pages/settings/platform/index.tsx` | isStatusFilter, isSectionId, value, value |
| `admin-front/src/pages/system/jobs-outbox/index.tsx` | reason, action, submitAction, cause |
| `admin-front/src/pages/system/object-storage/index.tsx` | filterOptions, values |
| `admin-front/src/pages/transactions/components/InboundEventDrawer.tsx` | load, t, loading, error, bodyProps, ... |
| `admin-front/src/pages/transactions/components/PayloadRows.tsx` | parsed, t, rows.default, id, props, ... |
| `admin-front/src/pages/transactions/payloadRows.ts` | rows, source, key, value, ParsedText, ... |
| `admin-front/src/pages/users/[id].tsx` | value, AcademySummary, exams, badges, now, ... |
| `admin-front/src/plugins/localization/index.ts` | setLocale, locale |
| `admin-front/src/state/user/index.ts` | hasAllAuthorities, required |
| `admin-front/src/uiConfig.tsx` | exportXlsx, translated |
| `admin-front/src/utils/arabic.ts` | toArabicIndicDigits, input |
| `admin-front/src/utils/auditSummary.ts` | changedAuditKeys, value, rank, key, parts, ... |
| `admin-front/src/utils/authorities.ts` | required, required, mapHasAllAuthorities, mapHasAuthority, UserAuthoritiesMapType, ... |
| `admin-front/src/utils/backupsGuard.ts` | webCrypto, bytes, fallbackRandomId, index, newIdempotencyKey, ... |
| `admin-front/src/utils/common/index.ts` | generateRandomNumber, isEmpty, selector, obj, generateRandomString, ... |
| `admin-front/src/utils/errors/extractor/index.ts` | error, extractApiErrorPayload |
| `admin-front/src/utils/reports/diagnostics.ts` | value, normalizeDiagnostic, layer, payload, isRecord, ... |
| `admin-front/src/utils/rks/index.ts` | path, parsePath |
| `admin-front/src/utils/xlsx/tableHeadersToXlsxHeaders.ts` | props, headers, translatedHeaders, translateTableHeadersToXlsxHeader, th, ... |
| `admin-front/src/utils/xlsx/templateDownload.ts` | primaryColor, filename, downloadXlsxWorkbook, color, headers, ... |
| `backend-rs/tools/codegen/lib/emit.ts` | catalogType, catalog, field, schema, renderCatalog |
| `backend-rs/tools/codegen/lib/prisma.ts` | parts, parseCompositeId, isRawIdentifier, seen, isEnum, ... |
| `backend-rs/tools/golden/generate.ts` | keyOrderCases, parseArgs, file, options, index, ... |
| `backend-rs/tools/parity/edge-launcher.ts` | isEdgeChannel, value |
| `backend-rs/tools/parity/fixtures.ts` | FixtureCase, channelValue, FixtureFile, channel, rawCases, ... |
| `backend-rs/tools/parity/normalize.ts` | NormalizeOptions, value, value, compile, tokens, ... |
| `backend-rs/tools/parity/parity-md.ts` | key, routePath, key, sortedNotes, staleStatuses, ... |
| `backend-rs/tools/parity/replay.ts` | channels, value, parseChannels, channel |
| `backend-rs/tools/route-inventory/index.ts` | generatedKeys, removed, committedKeys, committedSites, committedMap, ... |
| `backend-rs/tools/seed-snapshot/gen.ts` | blueprint, gateway, snapshotFor |
| `checkout-back/lib/coreInternalClient.ts` | eligiblePool, now, excluded, nodes, halfOpen |
| `checkout-back/lib/requestLogger/index.ts` | formatDuration, header, methodColor, durationMs, logger.end, ... |
| `checkout-back/lib/security/index.ts` | corsAllowList, allowedOrigins, handler |
| `checkout-back/test/core-internal-client.test.ts` | upstreams, closeUpstreams |
| `checkout-back/test/helpers/core.ts` | close |
| `checkout-back/test/helpers/upstream.ts` | close |
| `checkout-front/src/utils/arabic.ts` | toArabicIndicDigits, input |
| `checkout-front/src/utils/common/index.ts` | generateRandomString, obj, isEmpty, selector, n, ... |
| `checkout-front/src/utils/rks/index.ts` | Key, parsePath, path |
| `checkout-front/src/utils/security/embedPolicy.ts` | wanted, sanitizeSandbox, requested, granted |
| `companion-app/scripts/build-bundle.ts` | visit, key, path, item, walkStrings, ... |
| `companion-app/src/content/store.ts` | order, trackId, id, lessonsForTrack, track, ... |
| `companion-app/src/features/academy/labScoring.ts` | scoreLab, id, hintsUsed, answers, tasks, ... |
| `companion-app/src/features/academy/progress.ts` | data, lessonsDone, trackStats, track, TrackStats, ... |
| `companion-app/src/features/tools/engine/attemptStates.ts` | reachableStateIds, changed, reachable, event, data |
| `companion-app/src/features/tools/engine/crypto.ts` | input, canonicalStringFor, keys, direction, fields |
| `companion-app/src/features/tools/engine/visibleRails.ts` | routes, linkWhitelist, withinWindow, input, route, ... |
| `companion-app/src/lib/data.ts` | GuideReadEntry, LessonProgress, LabProgress, labBest, isDateKey, ... |
| `companion-app/src/lib/markdown.ts` | situationTitles, terms, articles, situations, keys, ... |
| `companion-app/tests/content.test.ts` | match, value, walk |
| `companion-app/tests/helpers.ts` | T, toMap, items |
| `core-back/api/internal/admin.ts` | runbooks, entry, schema, merchantIds, amlScreeningRow, ... |
| `core-back/api/internal/adminOperations.ts` | statuses, route handler, countOf, groups, buildTransactionSummary, ... |
| `core-back/api/internal/adminReportEngine.ts` | bundleId, requiredByFile, actor, requiredAssets, error, ... |
| `core-back/api/internal/backups.ts` | runWrites, drillWrites, syncDaemonCatalog, overview |
| `core-back/api/internal/checkout.ts` | showMerchant, raw, codes, stringList, isTier, ... |
| `core-back/api/internal/merchant.ts` | volumeThreshold, scope, authorities, merchantId, ids, ... |
| `core-back/api/internal/merchantReportEngine.ts` | platformDefault, type, files, merchantFallbackUsed, _suggestedAccess, ... |
| `core-back/api/internal/sandboxControl.ts` | applications, merchantId, row, merchantId, wallets, ... |
| `core-back/api/middleware/authDoubleCheck.ts` | appScopeIds, claims, existing, value, parseAuthorities, ... |
| `core-back/engine/academy/catalog.ts` | id, catalog, moduleTitle, labOf, isBadgeValid, ... |
| `core-back/engine/academy/examEngine.ts` | state, pool, module, candidate, out, ... |
| `core-back/engine/academy/grading.ts` | correct, oidOf, picked, points, textOf, ... |
| `core-back/engine/academy/progress.ts` | isLabPassed, catalog, lab, passPercent, labId |
| `core-back/engine/academy/service.ts` | state, deps, bank, reviewRequired, examId, ... |
| `core-back/engine/academy/team.ts` | stamps, email, track, updated, buildTeamResponse, ... |
| `core-back/engine/academy/types.ts` | QType, ExamStartResponse, EligibilityMissing, ExamResult, ExamQuestionPublic, ... |
| `core-back/engine/apiConsumer/ApiConsumer.ts` | depth, item, child, visit, child |
| `core-back/engine/compliance/incidents.ts` | input, incidentReportPayload |
| `core-back/engine/compliance/reporting/baselineSchemas.ts` | columns, values |
| `core-back/engine/compliance/reporting/types.ts` | DocxNarrativeSchema, DocxNarrativeTable, TransformPipe, DocxNarrativeSection |
| `core-back/engine/compliance/tippingOff.ts` | variables, template, containsAmlVariable |
| `core-back/engine/crypto/CryptoEngine.ts` | fields, output, value, sortedObject, sortedKeyValueAmp, ... |
| `core-back/engine/db/money.ts` | sumMoney, values |
| `core-back/engine/flow/GoLiveGateValidator.ts` | ChannelVerificationMethod, ChannelVerificationEvidence |
| `core-back/engine/flow/VisibleRailsResolver.ts` | rail, matching, input, degraded, profile, ... |
| `core-back/engine/guards/AmlRuleEngine.ts` | structuringBands, rules, now |
| `core-back/engine/guards/ScreeningProvider.ts` | toWatchlistEntry, version, parsePublishedWatchlist, entries, PublishedWatchlist, ... |
| `core-back/engine/ledger/LedgerPoster.ts` | inserted, bun, lineIds, existing, entry, ... |
| `core-back/engine/reconciliation/StatementIngestor.ts` | current, headers, parsed, text, content, ... |
| `core-back/engine/reportStudio/assetStorage.ts` | file, stored, entries, params, safePath, ... |
| `core-back/engine/reportStudio/autocompleteProviders.ts` | dbReadOnly, buildPaymentGatewayAutocompleteProviders, currencies.search |
| `core-back/engine/reportStudio/merchantHostConfig.ts` | sql, description, result, models, catalog, ... |
| `core-back/engine/reportStudio/paymentGatewayHostConfig.ts` | servedBy, deps, replicaUrl, createPaymentGatewayReportHostConfig, dbReadOnlyPort, ... |
| `core-back/engine/reportStudio/schemaCatalog.ts` | candidates, RawRelation, relations, findInverseRelation, named, ... |
| `core-back/engine/specImporter/SpecSimulator.ts` | spec, pathParameters, cryptoProfileIdByName, SimulateOptions, options, ... |
| `core-back/engine/specImporter/specSchema.ts` | IntegrationSpec |
| `core-back/engine/specImporter/specValidator.ts` | SpecSemanticResult, SpecDiagnostic |
| `core-back/engine/transforms/TransformPipeline.ts` | value, output, sortedObject, key |
| `core-back/engine/webhooks/events.ts` | webhookEventId, outboxId |
| `core-back/engine/webhooks/fanout.ts` | createWebhookFanout, options |
| `core-back/engine/workers/KybExpiryWorker.ts` | db, requiredDocuments, requiredFor, changed, today, ... |
| `core-back/engine/workers/PlatformMonitorWorker.ts` | activeKeys |
| `core-back/engine/workers/backupMonitorChecks.ts` | run, run, lastFull, drillAt, drill, ... |
| `core-back/engine/workers/communicationMonitorChecks.ts` | authorities, role, canConfigure, value, asArray, ... |
| `core-back/engine/workers/deadlines/businessTime.ts` | holidays, source, entry, parseHolidays, value |
| `core-back/engine/workers/platformMonitorChecks.ts` | result, run, timer, error |
| `core-back/engine/workers/workerRuntime.ts` | records, snapshot, workers, WorkerHealthSnapshot, toIso, ... |
| `core-back/generated/prisma/internal/prismaNamespace.ts` | Payload |
| `core-back/lib/approvalQueue.ts` | pascalCaseApprovalSubjectType, normalized |
| `core-back/lib/auth/confidentialAccess.ts` | hasAllAuthorities, AuthenticatedAdminActor, actor, requiredList |
| `core-back/lib/auth/index.ts` | audience, verifySessionToken, SessionChannel, payload, SessionClaims, ... |
| `core-back/lib/communication/settingsWrite.ts` | listPlatformSettingsForApi, byVersion, secret, relevant, rows, ... |
| `core-back/lib/db/connectionConfig.ts` | databaseUrl, isPostgresUrl, buildPostgresPoolConfig, PostgresPoolConfig, options, ... |
| `core-back/lib/db/waitBudgets.ts` | poolConnectTimeoutMs, maxWait, prismaTransactionOptions, fallback |
| `core-back/lib/docx/regulatoryDocx.ts` | asRecord, body, input, issues, Scope, ... |
| `core-back/lib/globalSearch.ts` | executeGlobalSearch, paymentAttemptProvider.canAccess, fetchCandidates, row, validated, ... |
| `core-back/lib/joinRequestOnboarding.ts` | computeJoinRequestReadiness, approvalPending, payoutBankReady, ownersReady, readRequiredDocuments, ... |
| `core-back/lib/kybReview.ts` | ownersTotal, normalizeEntityName, input, merchantId, payoutOwnerMismatch, ... |
| `core-back/lib/merchantOps.ts` | source, payload, MerchantPatchOperation, merchantPatchOperations, value, ... |
| `core-back/lib/objectStorageSdk/holderRegistry.ts` | merchantBundles, rows, staffBundles, rows, holderIds, ... |
| `core-back/lib/objectStorageSdk/index.ts` | activeLocks, releasedDanglingLocks, lock, existingSet, holderType, ... |
| `core-back/lib/objectStorageSdk/types.ts` | StorageHolderType |
| `core-back/lib/rawBody/index.ts` | isRawBodyPath, path |
| `core-back/lib/reportEngineSdk/compiler/InputFormZodCompiler.ts` | field, compileReportInputsToZodObject, resolved, now, shape, ... |
| `core-back/lib/reportEngineSdk/compiler/TransformPipelineExecutor.ts` | DatasetMap |
| `core-back/lib/reportEngineSdk/index.ts` | stored, asset, raw, mergedInputs, parsedAsset, ... |
| `core-back/lib/reportEngineSdk/migrations/buildMigrationPrompt.ts` | renderGuide, guide, subject, compatibility |
| `core-back/lib/reportEngineSdk/preview/MockReportBundleBuilder.ts` | host, running, now, assets, host, ... |
| `core-back/lib/reportEngineSdk/runtime/PostgresReadOnlyExecutor.ts` | assertPureSelectSql, sql, error, walkPlan, error, ... |
| `core-back/lib/reportEngineSdk/specHash.ts` | sortKeys, value, source, key, sorted |
| `core-back/lib/reportEngineSdk/transcript/ReportTranscriptBuilder.ts` | renderModelSection, host, mandatoryFilters, options, buildReportRepairPrompt, ... |
| `core-back/lib/reportEngineSdk/transcript/reportableModels.ts` | isReportableModel, tableName |
| `core-back/lib/reportEngineSdk/types/hostConfig.ts` | ReadOnlyQueryResult, ReadOnlyDatabasePort, ReportEngineHostConfig, ExplainPlanSummary, CatalogModelDef, ... |
| `core-back/lib/reportEngineSdk/types/normalizeReportSpec.ts` | normalizeReportSpec, value, source, isRecord, asRecord, ... |
| `core-back/lib/reportEngineSdk/verifier/AssetBundleValidator.ts` | text, parseCsvRows, records, headers |
| `core-back/lib/reportEngineSdk/verifier/MerchantScopeValidator.ts` | where, ds, fallback, alias, hasPredicate, ... |
| `core-back/lib/reportEngineSdk/verifier/ReportDryRunSimulator.ts` | firstErrorLayer, diagnostics, specMissing, buildLayerScorecard |
| `core-back/lib/search/engine.ts` | key, timestamp, SearchProviderPlugin, seenIds, actor, ... |
| `core-back/lib/search/types.ts` | SearchResultItem |
| `core-back/lib/storageEngine/auditAndLogAdapters.ts` | values, placeholders, flushIntervalMs, placeholders, stepBatch, ... |
| `core-back/lib/storageEngine/index.ts` | engine.shutdown |
| `core-back/lib/storageEngine/ledgerShardWriter.ts` | createLedgerShardWriter |
| `core-back/lib/storageEngine/outboxWorkers.ts` | deltas, rows, OutboxBacklogStats, rows, value, ... |
| `core-back/lib/storageEngine/readStoreAdapter.ts` | getReplicaStates, stopLsnMonitor |
| `core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts` | keyOrPrefix, del, key |
| `core-back/lib/storageEngine/uowAdapter.ts` | uniqueSorted, row, storageTx.lockGlAccountShardsSorted, rows, tuples, ... |
| `core-back/lib/webhooks/egress.ts` | lookupOptions, callback, _hostname, request.lookup |
| `core-back/prisma/client/base.ts` | databaseUrl, createClientForUrl, databaseUrl, adapterFor |
| `core-back/prisma/seedBlueprints.ts` | gateway, BlueprintCatalogEntry, blueprint, versionNumber, blueprint, ... |
| `core-back/prisma/syntheticSeeder/builders.ts` | minDate, glAccountId, ctx, accountBalance, dates |
| `core-back/prisma/syntheticSeeder/context.ts` | loadReferences, RouteRef, CredentialRef, GlRef, requiredDocuments, ... |
| `core-back/prisma/syntheticSeeder/sync/bulkDataWriter.ts` | offset, offset, prisma, bulkDataWriter, model, ... |
| `core-back/prisma/syntheticSeeder/sync/fakeRailsBulkSyncClient.ts` | syncedIds, endpoint, response, syncedEvents, syncable, ... |
| `core-back/prisma/syntheticSeeder/verify/invariants.ts` | known, externalIds, value, target, ctx, ... |
| `core-back/prisma/syntheticSeeder/verify/postSeedAudit.ts` | auditOperatorCases, auditInMemory, invariants, entries, receivedAt, ... |
| `core-back/test/academy-exam-engine.test.ts` | correct, env, userId, makeDeps, options, ... |
| `core-back/test/academy-progress.test.ts` | makeDeps, store |
| `core-back/test/admin-commerce.test.ts` | auditActions, entityId |
| `core-back/test/admin-slice/admin-ledger.test.ts` | refType, post, entry, description, lines |
| `core-back/test/admin-slice/harness.ts` | postEntry, amount, EntryLine, sums, total, ... |
| `core-back/test/automation/aml-event-rescreening.test.ts` | merchantId, screenings, trigger |
| `core-back/test/automation/audit-chain-anchor.test.ts` | cases |
| `core-back/test/automation/backup-monitor.test.ts` | keysOf, findings |
| `core-back/test/automation/deadline-worker.test.ts` | operatorCase, subjectType, subjectId, input, row, ... |
| `core-back/test/automation/expiry-notice.test.ts` | id, stages, type |
| `core-back/test/automation/journal-partition.test.ts` | partitionNames |
| `core-back/test/automation/kyb-expiry-cursor.test.ts` | merchant.findMany, matchesStatus, merchant, args, args, ... |
| `core-back/test/automation/outbox-dead-letter.test.ts` | ids, projectedSnapshot, pendingIds, snapshot, snapshotRows, ... |
| `core-back/test/automation/platform-monitor.test.ts` | expectTripsOnceAndClears, race, clear, clear, trip, ... |
| `core-back/test/automation/runtime-wiring.test.ts` | runtime, names |
| `core-back/test/automation/statement-schedule.test.ts` | cases, id, id, caseOf |
| `core-back/test/backup-admin/backup-admin-routes.test.ts` | daemon, policyPuts |
| `core-back/test/blueprint-seed.test.ts` | allSteps, name, blueprint, snapshot, result |
| `core-back/test/edge-cases/helpers.ts` | runId, reconciliation.listItemsByRun, _tx |
| `core-back/test/engine/engine-hardening.test.ts` | parameterTransforms, outputTransforms, flowInput |
| `core-back/test/engine/go-live-gates.test.ts` | greenEvidence |
| `core-back/test/engine/ledger.test.ts` | lines, debitTotal, creditTotal, journalLine.findMany, lines |
| `core-back/test/engine/shard-scaler.test.ts` | ids, _query, $queryRawUnsafe, T, values |
| `core-back/test/exhaustive/01-schema/indexes-and-query-plans.test.ts` | indexName, name, indexColumns, indexNames, table, ... |
| `core-back/test/exhaustive/01-schema/models-and-columns.test.ts` | column, table, isEnumType, columnsByTableTables, columnsByTable, ... |
| `core-back/test/exhaustive/01-schema/unique-and-fk-constraints.test.ts` | ForeignKeyExpectation, columns, UniqueConstraint, expectation, index, ... |
| `core-back/test/exhaustive/02-ledger/property-fuzzer-10k.test.ts` | asBalances |
| `core-back/test/exhaustive/03-transforms-crypto/crypto-profiles-and-vault.test.ts` | fields, segment, sortedObject, readPath, mode, ... |
| `core-back/test/exhaustive/04-rail-engine/_engineHarness.ts` | channel, callbackInbox.accept, dedupeKey, key |
| `core-back/test/exhaustive/05-api-matrix/list-query-filters-all-27-endpoints.test.ts` | where, CASES.assert, built |
| `core-back/test/exhaustive/06-concurrency/multi-node-workers-skip-locked.test.ts` | handler, client, batchSize, worker |
| `core-back/test/exhaustive/07-workflows/recon-and-go-live-gates.test.ts` | passingEvidence |
| `core-back/test/exhaustive/10-seeder-and-deploy/synthetic-seeder-safety-and-audit.test.ts` | gatewayEnvironment.findMany |
| `core-back/test/exhaustive/_dbFactory.ts` | column, table, error, table, candidateNames, ... |
| `core-back/test/exhaustive/_harness.ts` | probeDatabase, code, currentDatabase, rows, rows, ... |
| `core-back/test/fixtures/otpSpec.ts` | brokenSpec, otpSpec, spec |
| `core-back/test/helpers/backgroundJobFake.ts` | args, row, value, where, count, ... |
| `core-back/test/helpers/fakePrisma.ts` | doomedSteps, count, fakeTableNames, tableName, deleteMany, ... |
| `core-back/test/helpers/fakeRepositories.ts` | _tx, risk.listScreenings, onboarding.listBeneficialOwners, risk.listAmlCases, filter, ... |
| `core-back/test/helpers/governanceFake.ts` | where, findMany, deleteMany, remaining, value, ... |
| `core-back/test/helpers/guardsFake.ts` | glAccount.findFirst, paymentAttempt.findMany, paymentAttempt.findMany, paymentAttempt.findFirst, glAccount.findFirst |
| `core-back/test/helpers/retentionFake.ts` | journalLine.findMany, row, args, where, toJournalLine |
| `core-back/test/helpers/seederFixture.ts` | percent, credentials, route, refs, cost, ... |
| `core-back/test/ledger-checkpoint-worker.test.ts` | sweeps, proposals |
| `core-back/test/ledger-raw-sql-parity.test.ts` | property, client.get, value, _target |
| `core-back/test/ledger-shard-repair-api.test.ts` | pay |
| `core-back/test/ledger-shard-scaling.test.ts` | glAccountId, perShard, expectedTotalLines, audits, lines, ... |
| `core-back/test/load/ledger-load.ts` | sample, tps, check, procs, percentile, ... |
| `core-back/test/merchant-read-scope.test.ts` | entityId, auditActions |
| `core-back/test/partition-truncate-guard.test.ts` | rows, unguardedPartitions |
| `core-back/test/phase2-ledger-and-governance.test.ts` | journalEntry.findFirst, entry |
| `core-back/test/remediation-high.test.ts` | row, count, key, isPlainObject, expected, ... |
| `core-back/test/report-tenant-and-filing-integrity.test.ts` | db |
| `core-back/test/reportEngineSdk/MerchantReportApplicationScope.test.ts` | db, capture, calls |
| `core-back/test/reportEngineSdk/PiiAndAccess.test.ts` | usersSpec, amlSpec |
| `core-back/test/reportEngineSdk/RouteOrder.test.ts` | RegisteredRoute, router, registered |
| `core-back/test/reportEngineSdk/helpers.ts` | spec, addAmlDataset, T, rows, FakeReadOnlyPort, ... |
| `core-back/test/reporting-rule-evaluator.test.ts` | source.listReportsForAttempt, attemptId |
| `core-back/test/retention-worker.test.ts` | rows, ids |
| `core-back/test/runtime/production-adapters.test.ts` | alternatives, candidates, args, glAccountId, args, ... |
| `core-back/test/security-regressions/gap-019-020-027-session.test.ts` | keys, del, key |
| `core-back/test/spec-importer.test.ts` | codes, spec |
| `core-back/test/spec-materializer.test.ts` | spec, buildSpec |
| `core-back/test/storage-engine/helpers/db.ts` | options, client, refPrefix, cleanupLedger, createPrisma, ... |
| `core-back/test/storage-engine/leader-election-pgbouncer.test.ts` | child, waitForExit |
| `core-back/test/storage-engine/log-sink.test.ts` | asPool, stepBatches, accessBatches, CapturePool, pool, ... |
| `core-back/test/storage-engine/outbox-workers.test.ts` | value, normalizingClient.get, property, target |
| `core-back/test/storage-engine/performance/ledger-query-pruning-and-accuracy.test.ts` | rows, planText |
| `core-back/test/storage-engine/read-store.test.ts` | client.$queryRaw, calls, next |
| `core-back/test/synthetic-seeder-realism.test.ts` | failureShare, ctx, attempts, shape, railId |
| `core-back/test/worker-runtime-health.test.ts` | backgroundJob.count, backgroundJob.findFirst, queued |
| `deploy/backup-daemon/src/artifactStore.ts` | list, prefix, normalized |
| `deploy/backup-daemon/src/backupEngine.ts` | trimmed, stdout, rows, parseWalGBackupList |
| `deploy/backup-daemon/src/catalogStore.ts` | hasFinishedJob, whenMirrored, id |
| `deploy/backup-daemon/src/commandRunner.ts` | timer, command, envKeys, timedOut, args, ... |
| `deploy/backup-daemon/src/config.ts` | T, value, value, entry, key, ... |
| `deploy/backup-daemon/src/index.ts` | shutdown, signal |
| `deploy/backup-daemon/src/jobQueue.ts` | positionOf, done, QueueFullError, spec, key, ... |
| `deploy/backup-daemon/src/objectStorageBackup.ts` | restored, compareObjectStorageManifest, manifest, missing, expected, ... |
| `deploy/backup-daemon/src/restoreDrillRunner.ts` | value, isRecord |
| `deploy/backup-daemon/src/scheduler.ts` | stop, whenIdle |
| `deploy/backup-daemon/src/server.ts` | cn, dnsNames, allowed, cert, PeerCertificateLike, ... |
| `deploy/backup-daemon/test/commandRunner.test.ts` | start, controller |
| `deploy/backup-daemon/test/jobQueue.test.ts` | run, run, rerun.run, run, run, ... |
| `deploy/backup-daemon/test/lab/two-host.lab.test.ts` | localDir, rsyncTo, result, remoteDir, excludes |
| `deploy/backup-daemon/test/pgNativeEngine.test.ts` | store, ids |
| `deploy/backup-daemon/test/startup.test.ts` | crashRetry.run, run, run, run, finishedRetry.run, ... |
| `deploy/backup-daemon/test/storage.test.ts` | page, next, start, client.list, all |
| `deploy/deploy.ts` | renderNginxTemplate, input, upstreamBlock, lanRules, withConditionals |
| `deploy/lib/configSchema.ts` | entries, withIpv6Loopback, cidrs |
| `deploy/lib/pkiManager.ts` | roles, current, certFilesForHost, material, seen, ... |
| `deploy/lib/preflight.ts` | renderPreflightReport, unitPid, matchesProcess, sameRepo, currentApp, ... |
| `deploy/lib/selection.ts` | requiresCoreDependency, options |
| `deploy/stress/cli.ts` | status, scenario, runId, failed, results, ... |
| `deploy/stress/harness.ts` | Measure, ScenarioResult, fn, error, runCleanups |
| `deploy/stress/probes.ts` | samples, isDown, urls, windows, stopping, ... |
| `deploy/stress/report.ts` | failed, meta, lines, results, renderReport, ... |
| `deploy/test-matrix/gates.ts` | node, stopped, ctx, totalSec, actions, ... |
| `deploy/test-matrix/intensity.ts` | isPlainObject, value |
| `deploy/test-matrix/labConfig.ts` | need, role, canonical, source, constructor, ... |
| `deploy/test-matrix/labSecrets.ts` | secretValues, secrets, extra |
| `deploy/test-matrix/report.ts` | gates, tally |
| `deploy/test-matrix/topologyDerivation.ts` | available, unknown, derived, topology, config, ... |
| `deploy/test/backupReliability.test.ts` | roles, names |
| `deploy/test/objectStorageDeploy.test.ts` | prefix, list |
| `deploy/test/pgAppRole.test.ts` | coreEnv, plan, config |
| `external-call::dep:.` | . |
| `external-call::dep:decimal.js` | decimal.js |
| `fake-rails-back/api/rails/index.ts` | actualParts, patternParts, segmentMatches, actual, pattern |
| `fake-rails-back/api/rails/internalNeomPayRouter.ts` | ledgerExport, rows, context |
| `fake-rails-back/api/rails/statementRouter.ts` | context, format, rows, to, header, ... |
| `fake-rails-back/engine/chaos/ChaosEvaluator.ts` | entry, flatten, value, entry, output |
| `fake-rails-back/engine/crypto/FakeCryptoSigner.ts` | value, sortKeys |
| `fake-rails-back/engine/db/index.ts` | rebuildAccountsForMerchantCopies, column, row, addColumn, db, ... |
| `fake-rails-back/test/accountsAndInspector.test.ts` | accountFor, index, accounts, railCode |
| `fake-rails-front/src/forms/FiltersContainer/index.tsx` | remove, field, value, remove, FiltersContainer.setup, ... |
| `fake-rails-front/src/pages/chaos-matrix/index.tsx` | onClick, result, onClick, result, onClick, ... |
| `fake-rails-front/src/pages/dashboard/index.tsx` | totalFor, statuses, metrics |
| `merchant-back/api/contract.ts` | normalizeAuthorities, record, value |
| `merchant-back/api/protected/applications.ts` | context, path |
| `merchant-back/api/upload.ts` | fields, uploadSingleAny |
| `merchant-back/lib/requestLogger/index.ts` | logger.end, formatDuration, body, output, durationMs, ... |
| `merchant-back/lib/security/index.ts` | handler, allowedOrigins, corsAllowList |
| `merchant-back/lib/security/sessionCookie.ts` | req, _res, next, payload, audiences, ... |
| `merchant-back/test/core-contract.test.ts` | type, matchesType, CoreField, value, FieldType |
| `merchant-back/test/core-internal-client.test.ts` | upstreams, closeUpstreams |
| `merchant-back/test/report-engine-route-order.test.ts` | registered, RegisteredRoute |
| `merchant-front/src/components/guide/GuideMarkdown.tsx` | renderTable, body, header, rows |
| `merchant-front/src/content/landing/landingModel.ts` | journalImbalance, lines |
| `merchant-front/src/features/ActionsList/index.tsx` | default |
| `merchant-front/src/features/AuthoritiesPicker/index.tsx` | group, getGroupSelectionCount, toggleGroupAuthorities, AuthoritiesPickerProps, allSelected, ... |
| `merchant-front/src/forms/FiltersContainer/index.tsx` | value, arrayValue, removeButton, key |
| `merchant-front/src/layouts/sections.tsx` | useSections, Section, Route, t, current |
| `merchant-front/src/lib/reportEngineSdk/components/ReportChartRenderer.ts` | values, t, renderChartSectionToSvg, dateLike, base, ... |
| `merchant-front/src/lib/reportEngineSdk/components/ReportInputForm.tsx` | result, onSearch, ReportInputForm.setup, searchTimers, query, ... |
| `merchant-front/src/lib/reportEngineSdk/components/ReportVectorDrawRenderer.tsx` | layoutNodeText, x, t, edgesSvg, renderVectorDrawSectionToSvg, ... |
| `merchant-front/src/lib/reportEngineSdk/render/reportHtmlRenderer.ts` | totalLabel, currency, formatHint, rows, kind, ... |
| `merchant-front/src/lib/reportEngineSdk/types/normalizeReportSpec.ts` | clone, value, source, UnknownRecord, value, ... |
| `merchant-front/src/lib/reportEngineSdk/utils/inputSections.ts` | buckets, sectionFor, field, ReportInputSection, ReportInputSectionId, ... |
| `merchant-front/src/pages/cashouts/index.tsx` | response, loadWallets, payload |
| `merchant-front/src/pages/dashboard/index.tsx` | rows, volumeChart, railChart, rows, chartInk |
| `merchant-front/src/pages/developers/tokens/index.tsx` | headers.Value |
| `merchant-front/src/pages/guide/developers/index.tsx` | applyRouteQuery, chapterId |
| `merchant-front/src/pages/guide/index.tsx` | keys, readItems, key, payload, source |
| `merchant-front/src/pages/pos/screen/[code].tsx` | attempts, frame, latest, source.onFrame, payload, ... |
| `merchant-front/src/pages/public/landing/index.tsx` | year, marqueePaused, brand, switchLocale, headline, ... |
| `merchant-front/src/pages/public/landing/motion.ts` | text, observe, splitWords, refresh, observer, ... |
| `merchant-front/src/pages/reports/chrome/index.tsx` | pickFile, files |
| `merchant-front/src/pages/reports/index.tsx` | sheets, exportExcel |
| `merchant-front/src/pages/sandbox/applications/index.tsx` | e, data, overview, loadSummary, create, ... |
| `merchant-front/src/pages/team/index.tsx` | row, TeamMember, member, authoritiesMap, onClick, ... |
| `merchant-front/src/pages/wallets/index.tsx` | payload, response, loadApplications |
| `merchant-front/src/state/sandbox/index.ts` | isSandboxPath, path |
| `merchant-front/src/state/user/index.ts` | hasAllAuthorities, required, hasOneOfAuthorities, required |
| `merchant-front/src/uiConfig.tsx` | translated, exportXlsx |
| `merchant-front/src/utils/arabic.ts` | input, toArabicIndicDigits |
| `merchant-front/src/utils/authorities.ts` | UserAuthorityType, mapHasAllAuthorities, UserAuthoritiesMapType, mapHasAuthority, map, ... |
| `merchant-front/src/utils/common/index.ts` | value, generateRandomString, recursiveSelect, obj, n, ... |
| `merchant-front/src/utils/rks/index.ts` | parsePath, path, Key |
| `merchant-front/src/utils/security/identityRedirect.ts` | list, raw, parseIdentityHosts |
| `merchant-front/src/utils/xlsx/tableHeadersToXlsxHeaders.ts` | downloadTableData, props, translatedHeaders |
| `packages/ui/src/charts/PgStatBarChartCard.tsx` | tooltip.formatter, parsed, numeric, escapeHtml, seriesName, ... |
| `packages/ui/src/charts/PgStatChartCard.tsx` | palette, themeAxis, axisList, axis, list, ... |
| `packages/ui/src/data/PgField.tsx` | label |
| `packages/ui/src/data/PgFormChecklist.tsx` | entries, setAll, entry, ids, current, ... |
| `packages/ui/src/data/json/JsonDiffViewer.tsx` | visibleEntries, entry, canToggle, operations.default, renderSide, ... |
| `packages/ui/src/data/json/JsonValueList.tsx` | props, visibleKeys, ordered, guard, value, ... |
| `packages/ui/src/data/json/jsonDiffModel.ts` | text, value, segments, options, options, ... |
| `packages/ui/src/data/table/HeaderFooter.tsx` | default |
| `packages/ui/src/data/table/Table.tsx` | index, keys, key, keys, keys, ... |
| `packages/ui/src/data/table/statusTone.ts` | value, value, normalized, value, color, ... |
| `packages/ui/src/data/table/types.ts` | row, T, selector, value, cellText, ... |
| `packages/ui/src/feedback/PgAlert.tsx` | controlledOpen, visible |
| `packages/ui/src/inputs/PgApiAutocomplete.tsx` | delay, cacheItems, item, seedCache, cause, ... |
| `packages/ui/src/inputs/PgCheckbox.tsx` | control |
| `packages/ui/src/inputs/PgFieldShell.tsx` | error, errorTextOf |
| `packages/ui/src/inputs/PgFormField.tsx` | value, messageOf |
| `packages/ui/src/inputs/PgTextField.tsx` | messages, errorMessagesOf |
| `packages/ui/src/inputs/PgTextarea.tsx` | errorMessagesOf, messages |
| `packages/ui/src/layout/PgShellPrimitives.tsx` | normalizeExpansion, value |
| `packages/ui/src/lib/formRegistry.ts` | control, api.resetValidation, first, result, api.validate, ... |
| `packages/ui/src/lib/overlayStack.ts` | openOverlaySnapshot, last, isTopOverlay, id, key |
| `packages/ui/src/lib/rules.ts` | explicit, touched, ruleOrLocal, forceShow, visibleError, ... |
| `packages/ui/src/lib/status.ts` | humaniseToken, upper, formatHumanStatus, raw, token |
| `packages/ui/test/data.test.tsx` | complete |
| `packages/ui/test/governance.test.ts` | violations, details |
| `scripts/project-design/build.ts` | migrations, read, missing, blueprint, lines, ... |
| `tests/e2e/admin/academy-exam.spec.ts` | questionHeading, path, at, value, wanted, ... |
| `tests/e2e/admin/academy-live.ts` | normalise, value |
| `tests/e2e/admin/table-and-padding-geometry.spec.ts` | positions, filters, box, sharedRows, expectAlignedFilterControls, ... |
| `tests/e2e/admin/wallet-details.spec.ts` | sum, all, url, linesPage, sum, ... |
| `tests/unit/builders-route-models.test.ts` | patch, codes |
| `tests/unit/ledger-ops-operations.test.ts` | sample, overrides |

## Connected Communities

- **e2e/admin +191 dirs** (155 cross-edges)
- **builders/model +87 dirs** (115 cross-edges)
- **test +67 dirs** (105 cross-edges)
- **components/guide +52 dirs** (55 cross-edges)
- **test +36 dirs** (55 cross-edges)
- **components/search +30 dirs** (45 cross-edges)
- **api/protected +17 dirs** (31 cross-edges)
- **backup-daemon/src +33 dirs** (28 cross-edges)
- **api/internal +70 dirs** (26 cross-edges)
- **tools/parity +25 dirs** (26 cross-edges)
- **builders/model +20 dirs** (22 cross-edges)
- **test +39 dirs** (17 cross-edges)
- **test +19 dirs** (17 cross-edges)
- **components/reports +18 dirs** (16 cross-edges)
- **storageEngine +10 dirs** (14 cross-edges)
- **lib/reportEngineSdk · formatReportValue** (13 cross-edges)
- **test-matrix · check** (13 cross-edges)
- **components/academy +2 dirs · AdminAcademyPage.setup** (11 cross-edges)
- **platform/components +26 dirs** (9 cross-edges)
- **core-back/lib +15 dirs** (9 cross-edges)
- **builders/model +1 dirs · summarizeSetting** (7 cross-edges)
- **test/helpers · matches** (7 cross-edges)
- **. +9 dirs** (6 cross-edges)
- **reportEngineSdk/render +4 dirs** (6 cross-edges)
- **ui/test +10 dirs** (6 cross-edges)
- **test +3 dirs · seedGlAccount** (5 cross-edges)
- **ui/src · t** (5 cross-edges)
- **reportEngineSdk/verifier +5 dirs** (5 cross-edges)
- **engine/academy** (5 cross-edges)
- **pages/transactions · push** (4 cross-edges)
- **engine/reportStudio +2 dirs** (4 cross-edges)
- **api/internal +1 dirs · detectDuplicateFlags** (4 cross-edges)
- **codegen/lib · parseEnumBlock** (4 cross-edges)
- **test/automation +27 dirs** (4 cross-edges)
- **. +6 dirs · parseModels** (4 cross-edges)
- **pages/kyb +49 dirs** (4 cross-edges)
- **pages/gateways · latencyOption** (4 cross-edges)
- **reportEngineSdk/verifier +6 dirs** (4 cross-edges)
- **tools/parity +11 dirs** (3 cross-edges)
- **engine/workers +2 dirs · tick** (3 cross-edges)
- **api/portal +10 dirs** (3 cross-edges)
- **engine/workers +15 dirs** (3 cross-edges)
- **components/guide +2 dirs** (3 cross-edges)
- **src/overlays +8 dirs** (3 cross-edges)
- **components/academy +2 dirs · once** (3 cross-edges)
- **src/lib +3 dirs · InputFields.setup** (3 cross-edges)
- **builders/model +5 dirs** (3 cross-edges)
- **codegen/lib · scanAttributes** (2 cross-edges)
- **components/search · saveRecentSearchQuery** (2 cross-edges)
- **components/academy · scoreLedger** (2 cross-edges)
- **components/academy +1 dirs** (2 cross-edges)
- **public/landing · useTilt** (2 cross-edges)
- **src/inputs · dedupe** (2 cross-edges)
- **data/json +3 dirs** (2 cross-edges)
- **compliance/reporting +6 dirs** (2 cross-edges)
- **reportEngineSdk/components · dependentValuesFor** (2 cross-edges)
- **engine/reportStudio +1 dirs · buildSchemaCatalog** (2 cross-edges)
- **storageEngine +3 dirs** (2 cross-edges)
- **pages/merchants · approvalActionLabel** (2 cross-edges)
- **engine/academy +1 dirs · parseStoredProgress** (2 cross-edges)
- **codegen/lib · resolveEnum** (2 cross-edges)
- **syntheticSeeder/generators +5 dirs** (2 cross-edges)
- **. +4 dirs · patchMigrationSql** (2 cross-edges)
- **api/internal +1 dirs · validateSpecSemantics** (2 cross-edges)
- **tools/parity +1 dirs · channelFromFilename** (2 cross-edges)
- **test +1 dirs · get** (2 cross-edges)
- **data/table +3 dirs** (2 cross-edges)
- **. +2 dirs · handleUploadError** (2 cross-edges)
- **src/lib · createMarkdown** (2 cross-edges)
- **test/automation +2 dirs · writeStepLog** (2 cross-edges)
- **tools/parity +15 dirs** (2 cross-edges)
- **test/engine +11 dirs** (2 cross-edges)
- **gateways/ai-import · verifySpec** (2 cross-edges)
- **project-design** (2 cross-edges)
- **reportEngineSdk/types +1 dirs · executeTransformPipeline** (2 cross-edges)
- **engine/ledger +13 dirs** (2 cross-edges)
- **ui/src · renderRaw** (2 cross-edges)
- **components/guide +1 dirs · searchGuideDocuments** (2 cross-edges)
- **. +2 dirs · renderChartSectionToSvgString** (2 cross-edges)
- **test/admin-slice +3 dirs** (2 cross-edges)
- **codegen/lib · findBlocks** (1 cross-edges)
- **. +5 dirs** (1 cross-edges)
- **test +4 dirs · create** (1 cross-edges)
- **engine/webhooks +2 dirs** (1 cross-edges)
- **pages/operator-cases · caseTypeMeta** (1 cross-edges)
- **test · withLedgerMaintenance** (1 cross-edges)
- **engine/db +2 dirs · moneyFromDecimal** (1 cross-edges)
- **test · completed** (1 cross-edges)
- **features/academy · scoreLedger** (1 cross-edges)
- **. +3 dirs · visit** (1 cross-edges)
- **public/landing +1 dirs** (1 cross-edges)
- **checkout-back/lib +2 dirs** (1 cross-edges)
- **pages/merchants · MerchantDetail** (1 cross-edges)
- **admin-back/lib · openCoreStream** (1 cross-edges)
- **deploy/lib +3 dirs** (1 cross-edges)
- **engine/reportStudio +3 dirs** (1 cross-edges)
- **academy/lab +1 dirs · reset** (1 cross-edges)
- **builders/model +3 dirs** (1 cross-edges)
- **engine/webhooks +1 dirs** (1 cross-edges)
- **checkout-back/lib · openCoreStream** (1 cross-edges)
- **engine/crypto · readFieldPath** (1 cross-edges)
- **components/guide · ContextHelpButton.setup** (1 cross-edges)
- **backup-daemon/test · at** (1 cross-edges)
- **api · compact** (1 cross-edges)
- **reportEngineSdk/types +1 dirs · compileDatasetQueryToSql** (1 cross-edges)
- **. +10 dirs** (1 cross-edges)
- **prisma +1 dirs** (1 cross-edges)
- **layouts +2 dirs** (1 cross-edges)
- **stress · check** (1 cross-edges)
- **xlsx +1 dirs** (1 cross-edges)
- **test/automation +2 dirs · acquireInstanceLock** (1 cross-edges)
- **test/helpers · findRow** (1 cross-edges)
- **reportEngineSdk/preview · requiredRowIndex** (1 cross-edges)
- **prisma/syntheticSeeder · checkInvariants** (1 cross-edges)
- **components/builders · MismatchPolicyBuilder.setup** (1 cross-edges)
- **objectStorageSdk +5 dirs** (1 cross-edges)
- **src/layout · onClick** (1 cross-edges)
- **core-back/lib +1 dirs · hasAuthority** (1 cross-edges)
- **features/academy +4 dirs** (1 cross-edges)
- **engine/reconciliation · parseConfig** (1 cross-edges)
- **test/automation · createOutboxFake** (1 cross-edges)
- **search · computeMatchScore** (1 cross-edges)
- **ui · normalizeOptions** (1 cross-edges)
- **compliance/reporting +1 dirs · validateNode** (1 cross-edges)
- **test/exhaustive · dbColumnName** (1 cross-edges)
- **tools/parity · normalizeResponse** (1 cross-edges)
- **auth · buildMerchantUserInfo** (1 cross-edges)
- **components/search · handleKeydown** (1 cross-edges)
- **reportEngineSdk/components · renderField** (1 cross-edges)
- **test +2 dirs · resetCoreAgent** (1 cross-edges)
- **test-matrix · pick** (1 cross-edges)
- **pages · summaryTab** (1 cross-edges)
- **src/lib · slugify** (1 cross-edges)
- **engine/db +3 dirs · evaluateAmlRules** (1 cross-edges)
- **data/table · rowTone** (1 cross-edges)
- **content/academy +1 dirs · Question** (1 cross-edges)
- **academy/lab +1 dirs · renderTask** (1 cross-edges)
- **builders/model +1 dirs · insertPlaceholder** (1 cross-edges)
- **backup-daemon/test +9 dirs** (1 cross-edges)
- **pages/academy · tile** (1 cross-edges)
- **builders/model +2 dirs** (1 cross-edges)
- **merchant-back/lib +2 dirs** (1 cross-edges)
- **api/internal · readFourEyesSetting** (1 cross-edges)
- **tools/golden +1 dirs · filterCanonicalFields** (1 cross-edges)
- **state/sandbox +1 dirs** (1 cross-edges)
- **tools/golden** (1 cross-edges)
- **test/helpers · table** (1 cross-edges)
- **merchants/components · toBadgeTone** (1 cross-edges)
- **test · attemptFor** (1 cross-edges)
- **reportEngineSdk/preview · sampleValue** (1 cross-edges)
- **builders/model · utcInputToIso** (1 cross-edges)
- **components/builders · validateRouteScope** (1 cross-edges)
- **api/internal +1 dirs · request** (1 cross-edges)
- **reportEngineSdk/components · layoutNodeText · ReportVectorDrawRenderer (39) #1** (1 cross-edges)
- **reportEngineSdk/components · layoutNodeText · ReportVectorDrawRenderer (39) #2** (1 cross-edges)
- **test/helpers · clean** (1 cross-edges)
- **features/academy · computeLabResult** (1 cross-edges)
- **reportEngineSdk/preview · placeholderAssetDataUrl** (1 cross-edges)
- **engine · validate** (1 cross-edges)
- **components/search · filterAndNormalizeServerGroups** (1 cross-edges)
- **reportEngineSdk/compiler** (1 cross-edges)
- **backup-daemon/src · run** (1 cross-edges)
- **src/data · emitModel** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1880")
explore(operation:"context", task:"understand test +225 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
