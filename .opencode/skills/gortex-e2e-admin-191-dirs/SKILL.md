---
name: gortex-e2e-admin-191-dirs
description: "Work in the e2e/admin +191 dirs area — 4067 symbols across 290 files (82% cohesion)"
---

# e2e/admin +191 dirs

4067 symbols | 290 files | 82% cohesion

## When to Use

Use this skill when working on files in:
- ``
- `admin-back/api/contract.ts`
- `admin-back/api/protected/academy.ts`
- `admin-back/lib/requestLogger/index.ts`
- `admin-back/test/academy-progress.test.ts`
- `admin-back/test/admin-surface.test.ts`
- `admin-back/test/backups.test.ts`
- `admin-back/test/helpers/upstream.ts`
- `admin-back/test/report-engine-edge.test.ts`
- `admin-back/test/search.test.ts`
- `admin-back/test/security-regressions.test.ts`
- `admin-front/public/report-engine/paged-preview-bridge.js`
- `admin-front/src/api/sandbox.ts`
- `admin-front/src/components/academy/CertificateView.tsx`
- `admin-front/src/components/academy/exam/ExamResult.tsx`
- `admin-front/src/components/academy/lab/LabResult.tsx`
- `admin-front/src/components/builders/CostModelBuilder.tsx`
- `admin-front/src/components/builders/LogoAssetPicker.tsx`
- `admin-front/src/components/builders/model/assets.ts`
- `admin-front/src/components/builders/model/costModel.ts`
- `admin-front/src/components/builders/model/settingsSchemas.ts`
- `admin-front/src/components/builders/model/settingsSearch.ts`
- `admin-front/src/components/gateway-wizard/StepSimulator.tsx`
- `admin-front/src/components/guide/useGuideProgress.ts`
- `admin-front/src/components/guide/useSafeguard.ts`
- `admin-front/src/components/ledger/AccountLinesTable.tsx`
- `admin-front/src/components/ledger/GlAccountDrawer.tsx`
- `admin-front/src/components/ledger/JournalEntryDrawer.tsx`
- `admin-front/src/components/ledger/LedgerRefLink.tsx`
- `admin-front/src/components/ledger/ShardRepairModal.tsx`
- `admin-front/src/components/ledger/format.ts`
- `admin-front/src/components/ledger/mutationReason.ts`
- `admin-front/src/components/search/targets.ts`
- `admin-front/src/layouts/default.tsx`
- `admin-front/src/pages/academy/index.tsx`
- `admin-front/src/pages/academy/lesson.tsx`
- `admin-front/src/pages/academy/module.tsx`
- `admin-front/src/pages/academy/team.tsx`
- `admin-front/src/pages/academy/track.tsx`
- `admin-front/src/pages/academy/tracks.tsx`
- `admin-front/src/pages/adjustments/index.tsx`
- `admin-front/src/pages/aml/cases/index.tsx`
- `admin-front/src/pages/aml/reporting-studio/index.tsx`
- `admin-front/src/pages/aml/reports/index.tsx`
- `admin-front/src/pages/aml/rules/components/ReportingRulesTab.tsx`
- `admin-front/src/pages/aml/rules/index.tsx`
- `admin-front/src/pages/aml/screenings/index.tsx`
- `admin-front/src/pages/applications/index.tsx`
- `admin-front/src/pages/approvals/index.tsx`
- `admin-front/src/pages/approvals/types.ts`
- `admin-front/src/pages/audit-logs/index.tsx`
- `admin-front/src/pages/cashouts/index.tsx`
- `admin-front/src/pages/credential-sets/index.tsx`
- `admin-front/src/pages/credential-sets/model.ts`
- `admin-front/src/pages/dashboard/index.tsx`
- `admin-front/src/pages/disputes/evidenceModel.ts`
- `admin-front/src/pages/disputes/index.tsx`
- `admin-front/src/pages/filing-adapters/index.tsx`
- `admin-front/src/pages/finance/invariant/index.tsx`
- `admin-front/src/pages/finance/journal-entries/index.tsx`
- `admin-front/src/pages/finance/liquidity/index.tsx`
- `admin-front/src/pages/finance/liquidity/routeCaps.ts`
- `admin-front/src/pages/finance/pricing/index.tsx`
- `admin-front/src/pages/finance/profitability/index.tsx`
- `admin-front/src/pages/gateways/ai-import/index.tsx`
- `admin-front/src/pages/gateways/components/GatewayHealthDrawer.tsx`
- `admin-front/src/pages/gateways/index.tsx`
- `admin-front/src/pages/gateways/wizard/[id].tsx`
- `admin-front/src/pages/incidents/index.tsx`
- `admin-front/src/pages/join-requests/[id].tsx`
- `admin-front/src/pages/join-requests/index.tsx`
- `admin-front/src/pages/join-requests/new.tsx`
- `admin-front/src/pages/join-requests/types.ts`
- `admin-front/src/pages/kyb/[id].tsx`
- `admin-front/src/pages/kyb/components/KybDocumentPreview.tsx`
- `admin-front/src/pages/kyb/components/KybReviewDialog.tsx`
- `admin-front/src/pages/kyb/index.tsx`
- `admin-front/src/pages/merchants/[id].tsx`
- `admin-front/src/pages/merchants/commerceGovernance.ts`
- `admin-front/src/pages/merchants/components/ApplicationDetailDrawer.tsx`
- `admin-front/src/pages/merchants/components/ApplicationPolicyModal.tsx`
- `admin-front/src/pages/merchants/components/BeneficialOwnersCard.tsx`
- `admin-front/src/pages/merchants/components/MerchantAccessCard.tsx`
- `admin-front/src/pages/merchants/components/MerchantEditDialog.tsx`
- `admin-front/src/pages/merchants/components/MerchantTransactionDialog.tsx`
- `admin-front/src/pages/merchants/governedRequest.ts`
- `admin-front/src/pages/merchants/index.tsx`
- `admin-front/src/pages/merchants/ownerForm.ts`
- `admin-front/src/pages/merchants/types.ts`
- `admin-front/src/pages/operator-cases/[id].tsx`
- `admin-front/src/pages/operator-cases/index.tsx`
- `admin-front/src/pages/operator-cases/inquiries/index.tsx`
- `admin-front/src/pages/operator-cases/types.ts`
- `admin-front/src/pages/public/auth/forgot-password/index.tsx`
- `admin-front/src/pages/public/auth/login/index.tsx`
- `admin-front/src/pages/public/auth/reset-password/index.tsx`
- `admin-front/src/pages/public/not-found/index.tsx`
- `admin-front/src/pages/rails/index.tsx`
- `admin-front/src/pages/reconciliation/index.tsx`
- `admin-front/src/pages/reports/catalog/index.tsx`
- `admin-front/src/pages/reports/chrome/index.tsx`
- `admin-front/src/pages/reports/chrome/needs-migration/index.tsx`
- `admin-front/src/pages/reports/merchant-reports/index.tsx`
- `admin-front/src/pages/reports/needs-migration/index.tsx`
- `admin-front/src/pages/routes/components/RouteHealthDrawer.tsx`
- `admin-front/src/pages/routes/index.tsx`
- `admin-front/src/pages/sandbox/fake-rails/index.tsx`
- `admin-front/src/pages/sandbox/merchants/[id].tsx`
- `admin-front/src/pages/sandbox/merchants/index.tsx`
- `admin-front/src/pages/sandbox/overview/index.tsx`
- `admin-front/src/pages/settings/checkout-help/index.tsx`
- `admin-front/src/pages/settings/platform/components/CommunicationTab.tsx`
- `admin-front/src/pages/settings/platform/components/NewSettingDrawer.tsx`
- `admin-front/src/pages/settings/platform/components/SettingDetailDrawer.tsx`
- `admin-front/src/pages/settings/platform/components/SettingRow.tsx`
- `admin-front/src/pages/settings/platform/index.tsx`
- `admin-front/src/pages/system/backups/index.tsx`
- `admin-front/src/pages/system/jobs-outbox/index.tsx`
- `admin-front/src/pages/system/jobs-outbox/model.ts`
- `admin-front/src/pages/system/object-storage/index.tsx`
- `admin-front/src/pages/transactions/components/InboundEventDrawer.tsx`
- `admin-front/src/pages/transactions/index.tsx`
- `admin-front/src/pages/transactions/types.ts`
- `admin-front/src/pages/users/[id].tsx`
- `admin-front/src/pages/users/index.tsx`
- `admin-front/src/pages/wallets/[id].tsx`
- `admin-front/src/pages/wallets/index.tsx`
- `admin-front/src/plugins/i18n.ts`
- `admin-front/src/plugins/localization/index.ts`
- `admin-front/src/printables/PrintableField/index.tsx`
- `admin-front/src/state/app/index.ts`
- `admin-front/src/state/user/index.ts`
- `admin-front/src/tables/DataPage/index.tsx`
- `admin-front/src/tables/DataTable.tsx`
- `admin-front/src/uiConfig.tsx`
- `admin-front/src/utils/authorities.ts`
- `admin-front/src/utils/common/index.ts`
- `admin-front/src/utils/errors/extractor/index.ts`
- `admin-front/src/utils/reports/jsonSpec.ts`
- `admin-front/src/utils/security/sessionToken.ts`
- `admin-front/src/utils/snackBar/index.ts`
- `admin-front/src/utils/xlsx/templateDownload.ts`
- `backend-rs/tools/golden/check.ts`
- `backend-rs/tools/parity/normalize.test.ts`
- `checkout-back/lib/requestLogger/index.ts`
- `checkout-back/test/checkout-zero-trust.test.ts`
- `checkout-back/test/helpers/core.ts`
- `checkout-back/test/helpers/upstream.ts`
- `checkout-front/src/components/help/CheckoutHelpDrawer.tsx`
- `checkout-front/src/components/renderers/QrOrCodeRenderer.tsx`
- `checkout-front/src/components/renderers/RedirectRenderer.tsx`
- `checkout-front/src/features/sandbox/SandboxCheckoutInspector.tsx`
- `checkout-front/src/pages/pay/[linkKey]/index.tsx`
- `checkout-front/src/plugins/i18n.ts`
- `checkout-front/src/printables/PrintableField/index.tsx`
- `checkout-front/src/uiConfig.tsx`
- `companion-app/src/features/tools/engine/ledger.ts`
- `companion-app/src/lib/data.ts`
- `core-back/engine/academy/progress.ts`
- `core-back/engine/academy/types.ts`
- `core-back/engine/flow/NativeAdapterRegistry.ts`
- `core-back/engine/notifications/CommunicationTransport.ts`
- `core-back/engine/reportStudio/merchantHostConfig.ts`
- `core-back/engine/reportStudio/seedDefaultChromeSpecs.ts`
- `core-back/engine/specImporter/SpecMaterializer.ts`
- `core-back/engine/specImporter/SpecSimulator.ts`
- `core-back/engine/specImporter/specSchema.ts`
- `core-back/generated/prisma/browser.ts`
- `core-back/generated/prisma/client.ts`
- `core-back/generated/prisma/models/Incident.ts`
- `core-back/generated/prisma/models/IncidentLink.ts`
- `core-back/generated/prisma/models/ReconciliationItem.ts`
- `core-back/generated/prisma/models/ReconciliationRun.ts`
- `core-back/lib/env/index.ts`
- `core-back/lib/reportEngineSdk/index.ts`
- `core-back/lib/reportEngineSdk/transcript/ChromeTranscriptBuilder.ts`
- `core-back/lib/reportEngineSdk/transcript/ReportTranscriptBuilder.ts`
- `core-back/lib/storageEngine/auditAndLogAdapters.ts`
- `core-back/test/admin-slice/admin-rails-routes.test.ts`
- `core-back/test/automation/kyb-expiry-cursor.test.ts`
- `core-back/test/backup-admin/backup-control-client.test.ts`
- `core-back/test/edge-cases/catalog-140.test.ts`
- `core-back/test/engine/api-consumer.test.ts`
- `core-back/test/engine/ledger.test.ts`
- `core-back/test/engine/multipart-and-content-type.test.ts`
- `core-back/test/engine/step-executor.test.ts`
- `core-back/test/engine/suspense-settlement.test.ts`
- `core-back/test/exhaustive/01-schema/check-constraints-and-triggers.test.ts`
- `core-back/test/exhaustive/08-security-edge/stride-24-and-15-safeguards.test.ts`
- `core-back/test/gaps/gap-015-018-regressions.test.ts`
- `core-back/test/helpers/guardsFake.ts`
- `core-back/test/helpers/retentionFake.ts`
- `core-back/test/reportEngineSdk/AssetBundleValidator.test.ts`
- `core-back/test/retention-worker.test.ts`
- `core-back/test/storage-engine/performance/ledger-query-pruning-and-accuracy.test.ts`
- `core-back/test/synthetic-seeder-realism.test.ts`
- `deploy/backup-daemon/src/artifactStore.ts`
- `deploy/backup-daemon/src/pgNativeEngine.ts`
- `deploy/backup-daemon/src/restoreDrillRunner.ts`
- `deploy/backup-daemon/src/util.ts`
- `deploy/backup-daemon/test/helpers.ts`
- `deploy/backup-daemon/test/storage.test.ts`
- `deploy/deploy.ts`
- `deploy/provisioners/backupEngineProvisioner.ts`
- `deploy/test-matrix/intensity.ts`
- `deploy/test-matrix/topologies.ts`
- `deploy/test/backupReliability.test.ts`
- `deploy/test/frontendBuild.test.ts`
- `deploy/test/testMatrix.test.ts`
- `external-call::stdlib:@/router`
- `external-call::stdlib:qrcode`
- `fake-rails-back/engine/crypto/FakeCryptoSigner.ts`
- `fake-rails-back/test/api.test.ts`
- `fake-rails-back/test/security.test.ts`
- `fake-rails-back/test/webhook-target.test.ts`
- `fake-rails-front/src/components/RailChaosCard.tsx`
- `merchant-back/lib/requestLogger/index.ts`
- `merchant-back/test/core-contract.test.ts`
- `merchant-back/test/core-forwarding.test.ts`
- `merchant-back/test/helpers/upstream.ts`
- `merchant-back/test/security-regressions.test.ts`
- `merchant-back/test/webhooks-forwarding.test.ts`
- `merchant-front/src/api/sandbox.ts`
- `merchant-front/src/components/guide/GuideCodeBlock.tsx`
- `merchant-front/src/layouts/default.tsx`
- `merchant-front/src/pages/applications/index.tsx`
- `merchant-front/src/pages/cashouts/index.tsx`
- `merchant-front/src/pages/credentials/index.tsx`
- `merchant-front/src/pages/dashboard/index.tsx`
- `merchant-front/src/pages/developers/tokens/index.tsx`
- `merchant-front/src/pages/developers/webhooks/index.tsx`
- `merchant-front/src/pages/disputes/index.tsx`
- `merchant-front/src/pages/guide/index.tsx`
- `merchant-front/src/pages/links/index.tsx`
- `merchant-front/src/pages/onboarding/index.tsx`
- `merchant-front/src/pages/payments/index.tsx`
- `merchant-front/src/pages/pos/index.tsx`
- `merchant-front/src/pages/public/auth/forgot-password/index.tsx`
- `merchant-front/src/pages/public/auth/google-finish/index.tsx`
- `merchant-front/src/pages/public/auth/login/index.tsx`
- `merchant-front/src/pages/public/auth/register/index.tsx`
- `merchant-front/src/pages/public/auth/reset-password/index.tsx`
- `merchant-front/src/pages/public/auth/verify-email/index.tsx`
- `merchant-front/src/pages/reports/chrome/index.tsx`
- `merchant-front/src/pages/reports/chrome/needs-migration/index.tsx`
- `merchant-front/src/pages/reports/index.tsx`
- `merchant-front/src/pages/reports/needs-migration/index.tsx`
- `merchant-front/src/pages/reports/studio/index.tsx`
- `merchant-front/src/pages/sandbox/accounts/index.tsx`
- `merchant-front/src/pages/sandbox/applications/[id].tsx`
- `merchant-front/src/pages/sandbox/applications/index.tsx`
- `merchant-front/src/pages/sandbox/links/[id].tsx`
- `merchant-front/src/pages/sandbox/links/index.tsx`
- `merchant-front/src/pages/sandbox/overview/index.tsx`
- `merchant-front/src/pages/sandbox/payments/[id].tsx`
- `merchant-front/src/pages/sandbox/payments/index.tsx`
- `merchant-front/src/pages/sandbox/tokens/index.tsx`
- `merchant-front/src/pages/sandbox/wallets/[id].tsx`
- `merchant-front/src/pages/sandbox/wallets/index.tsx`
- `merchant-front/src/pages/statements/index.tsx`
- `merchant-front/src/pages/team/index.tsx`
- `merchant-front/src/pages/wallets/index.tsx`
- `merchant-front/src/plugins/i18n.ts`
- `merchant-front/src/printables/PrintableField/index.tsx`
- `merchant-front/src/state/app/index.ts`
- `merchant-front/src/state/user/index.ts`
- `merchant-front/src/tables/DataPage/index.tsx`
- `merchant-front/src/tables/DataTable.tsx`
- `merchant-front/src/uiConfig.tsx`
- `merchant-front/src/utils/xlsx/tableHeadersToXlsxHeaders.ts`
- `merchant-front/src/utils/xlsx/templateDownload.ts`
- `packages/ui/src/data/json/jsonDiffModel.ts`
- `packages/ui/src/testing/governanceAudit.ts`
- `tests/e2e/admin/academy-live.ts`
- `tests/e2e/admin/backups.spec.ts`
- `tests/e2e/admin/commerce-governance.spec.ts`
- `tests/e2e/admin/create.spec.ts`
- `tests/e2e/admin/finance.spec.ts`
- `tests/e2e/admin/guide-context.spec.ts`
- `tests/e2e/admin/guide-safeguard.spec.ts`
- `tests/e2e/admin/jobs-outbox.spec.ts`
- `tests/e2e/admin/merchants.spec.ts`
- `tests/e2e/admin/object-storage-style.spec.ts`
- `tests/e2e/admin/operator-cases.spec.ts`
- `tests/e2e/admin/platform-settings.spec.ts`
- `tests/e2e/admin/table-row-context-menu.spec.ts`
- `tests/e2e/admin/ui-polish.spec.ts`
- `tests/e2e/fixtures.ts`
- `tests/e2e/merchant/table-row-context-menu.spec.ts`
- `tests/unit/helpers/i18nScan.ts`

## Key Files

| File | Symbols |
|------|---------|
| `` | stringify, createElement, pop, entries |
| `admin-back/api/contract.ts` | entry, entry, key, value, entry, ... |
| `admin-back/api/protected/academy.ts` | now, request, rateLimit, next, retryAfterSec, ... |
| `admin-back/lib/requestLogger/index.ts` | output, output, value, key, redactHeaders, ... |
| `admin-back/test/academy-progress.test.ts` | options, path, method, call, headers |
| `admin-back/test/admin-surface.test.ts` | headers, call, path, options, method |
| `admin-back/test/backups.test.ts` | call, method, headers, path, options |
| `admin-back/test/helpers/upstream.ts` | payload, response, statusCode, respondJson |
| `admin-back/test/report-engine-edge.test.ts` | token, method, path, request, body |
| `admin-back/test/search.test.ts` | body, token, search |
| `admin-back/test/security-regressions.test.ts` | method, send, token, body, path |
| `admin-front/public/report-engine/paged-preview-bridge.js` | post |
| `admin-front/src/api/sandbox.ts` | FakeRailsAccountPage, sandboxPatch, FakeRailsTransactionRow, path, id, ... |
| `admin-front/src/components/academy/CertificateView.tsx` | copy, value |
| `admin-front/src/components/academy/exam/ExamResult.tsx` | copyExamResult, r, summary |
| `admin-front/src/components/academy/lab/LabResult.tsx` | summary, copyResult, lab, result |
| `admin-front/src/components/builders/CostModelBuilder.tsx` | tier, patch, found, change, errorFor, ... |
| `admin-front/src/components/builders/LogoAssetPicker.tsx` | error, error, LogoAsset, props, file, ... |
| `admin-front/src/components/builders/model/assets.ts` | assetMimeToContentType, mime |
| `admin-front/src/components/builders/model/costModel.ts` | put, text, text, field, out, ... |
| `admin-front/src/components/builders/model/settingsSchemas.ts` | isSettingUnchanged, original, form, def |
| `admin-front/src/components/builders/model/settingsSearch.ts` | list, entry, field, settingTitle, map, ... |
| `admin-front/src/components/gateway-wizard/StepSimulator.tsx` | submitForApproval, payload, runDryRun, e, parsedForm, ... |
| `admin-front/src/components/guide/useGuideProgress.ts` | lastRead, setGuideRead, read, loadGuideProgress, lastReadEntry, ... |
| `admin-front/src/components/guide/useSafeguard.ts` | openSafeguard, id, confirm |
| `admin-front/src/components/ledger/AccountLinesTable.tsx` | value, row, onFiltersCleared, refresh |
| `admin-front/src/components/ledger/GlAccountDrawer.tsx` | runRollup, error, runRollup, runScale, rollupOpen, ... |
| `admin-front/src/components/ledger/JournalEntryDrawer.tsx` | openReference, footer, target |
| `admin-front/src/components/ledger/LedgerRefLink.tsx` | LedgerRefLink.setup, props, t |
| `admin-front/src/components/ledger/ShardRepairModal.tsx` | submit, load, current, submitting, cause, ... |
| `admin-front/src/components/ledger/format.ts` | responseData, error, errorCodeOf, details, errorDetailsOf, ... |
| `admin-front/src/components/ledger/mutationReason.ts` | value, normalizeReason, value, reason, isValidReason |
| `admin-front/src/components/search/targets.ts` | type, get |
| `admin-front/src/layouts/default.tsx` | response, default, data, activator, activator, ... |
| `admin-front/src/pages/academy/index.tsx` | copyLearningSummary, summary |
| `admin-front/src/pages/academy/lesson.tsx` | summary, l, copyLessonSummary, header |
| `admin-front/src/pages/academy/module.tsx` | summary, m, copyModuleSummary, labsPassed, lessonsDone |
| `admin-front/src/pages/academy/team.tsx` | snapshot, summary, identifier, reason, byStatus, ... |
| `admin-front/src/pages/academy/track.tsx` | copyTrackSummary, tr, stats, summary |
| `admin-front/src/pages/academy/tracks.tsx` | copyTracksSummary, summary |
| `admin-front/src/pages/adjustments/index.tsx` | value, snapshot, type, amount, count, ... |
| `admin-front/src/pages/aml/cases/index.tsx` | url, payload, rows, response, state, ... |
| `admin-front/src/pages/aml/reporting-studio/index.tsx` | response, payload, load, addSheet, templateError, ... |
| `admin-front/src/pages/aml/reports/index.tsx` | response, lines, response, response, acknowledgeReport, ... |
| `admin-front/src/pages/aml/rules/components/ReportingRulesTab.tsx` | payload, promote, payload, pendingId, error, ... |
| `admin-front/src/pages/aml/rules/index.tsx` | row, count, openDetails, snapshot, escape, ... |
| `admin-front/src/pages/aml/screenings/index.tsx` | payload, value, row, value, key, ... |
| `admin-front/src/pages/applications/index.tsx` | refreshAll, PaymentLinkRow, Value, Value, TokenSummary, ... |
| `admin-front/src/pages/approvals/index.tsx` | refreshAll, lines, toggleRow, response, Value, ... |
| `admin-front/src/pages/approvals/types.ts` | ApprovalDetail, ApprovalRow, ApprovalSummary, ApprovalSubjectContext |
| `admin-front/src/pages/audit-logs/index.tsx` | row, payload, escape, onClick, rows, ... |
| `admin-front/src/pages/cashouts/index.tsx` | setView, detail, value, row, payload, ... |
| `admin-front/src/pages/credential-sets/index.tsx` | target, row, summary, cause, loadDetailFor, ... |
| `admin-front/src/pages/credential-sets/model.ts` | credentialStatusTone, status, emptyCreateDraft |
| `admin-front/src/pages/dashboard/index.tsx` | lines, payload, e, snapshot, data, ... |
| `admin-front/src/pages/disputes/evidenceModel.ts` | emptyEvidenceForm |
| `admin-front/src/pages/disputes/index.tsx` | evidenceProblemMessage, loadSummary, attachment, escape, problem, ... |
| `admin-front/src/pages/filing-adapters/index.tsx` | onClick, error, row, setStatus, error, ... |
| `admin-front/src/pages/finance/invariant/index.tsx` | row, runRollup, response, rows, key, ... |
| `admin-front/src/pages/finance/journal-entries/index.tsx` | row, row, onFiltersCleared, value, rows, ... |
| `admin-front/src/pages/finance/liquidity/index.tsx` | loadCaps, load, snapshot, refreshAll, exportSnapshot, ... |
| `admin-front/src/pages/finance/liquidity/routeCaps.ts` | RouteCapRow |
| `admin-front/src/pages/finance/pricing/index.tsx` | kind, label, PricingAuditEntry, response, payload, ... |
| `admin-front/src/pages/finance/profitability/index.tsx` | rows, currency, monoKey, snapshot, rows, ... |
| `admin-front/src/pages/gateways/ai-import/index.tsx` | loadTranscript, vocabularyEntries, downloadTranscript, e, payload, ... |
| `admin-front/src/pages/gateways/components/GatewayHealthDrawer.tsx` | copyHealthSummary, health, summary |
| `admin-front/src/pages/gateways/index.tsx` | exportExcel, row, error, onFiltersCleared, value, ... |
| `admin-front/src/pages/gateways/wizard/[id].tsx` | merged, newestFirst, code, secret, saveStep, ... |
| `admin-front/src/pages/incidents/index.tsx` | IncidentSummary, refreshSelected, error, error, row, ... |
| `admin-front/src/pages/join-requests/[id].tsx` | document, response, today, document, document, ... |
| `admin-front/src/pages/join-requests/index.tsx` | onClick, lines, count, openInspection, response, ... |
| `admin-front/src/pages/join-requests/new.tsx` | continueToDraft, footer |
| `admin-front/src/pages/join-requests/types.ts` | JoinRequestSummary, KybDocument, BeneficialOwner, MerchantSummary |
| `admin-front/src/pages/kyb/[id].tsx` | exportRecord, escape, cause, entry, response, ... |
| `admin-front/src/pages/kyb/components/KybDocumentPreview.tsx` | response, document, cause, load, mime, ... |
| `admin-front/src/pages/kyb/components/KybReviewDialog.tsx` | cause, submit |
| `admin-front/src/pages/kyb/index.tsx` | refreshAll, onClick, rowsData, error, snapshot, ... |
| `admin-front/src/pages/merchants/[id].tsx` | rows, response, field, request, mode, ... |
| `admin-front/src/pages/merchants/commerceGovernance.ts` | MutationOutcome, data, status, outcomeOfResponse, body |
| `admin-front/src/pages/merchants/components/ApplicationDetailDrawer.tsx` | response, payload, checklist, outcome, reason, ... |
| `admin-front/src/pages/merchants/components/ApplicationPolicyModal.tsx` | built, submit, draft, reason, application, ... |
| `admin-front/src/pages/merchants/components/BeneficialOwnersCard.tsx` | load, save, revealIdentity, total, body, ... |
| `admin-front/src/pages/merchants/components/MerchantAccessCard.tsx` | token, reason, cause, outcome, render, ... |
| `admin-front/src/pages/merchants/components/MerchantEditDialog.tsx` | cause, patch, value, clean, submit, ... |
| `admin-front/src/pages/merchants/components/MerchantTransactionDialog.tsx` | inquire, checklist, id, response, openInquiry, ... |
| `admin-front/src/pages/merchants/governedRequest.ts` | runGoverned, error, message, error, response, ... |
| `admin-front/src/pages/merchants/index.tsx` | count, payload, rows, MerchantsSummary, onFiltersCleared, ... |
| `admin-front/src/pages/merchants/ownerForm.ts` | emptyOwnerForm, owners, excludeId, ownerFormFrom, OwnerRole, ... |
| `admin-front/src/pages/merchants/types.ts` | MerchantStats |
| `admin-front/src/pages/operator-cases/[id].tsx` | refreshAfterAction, checklist, e, submitInquiry, userId, ... |
| `admin-front/src/pages/operator-cases/index.tsx` | loadSummary, value, updated, error, error, ... |
| `admin-front/src/pages/operator-cases/inquiries/index.tsx` | row, lines, t, row, openDetail, ... |
| `admin-front/src/pages/operator-cases/types.ts` | GatewayInquirySchedule, BulkInquiryResult, GatewayInquiryScheduleSummary |
| `admin-front/src/pages/public/auth/forgot-password/index.tsx` | submit, e |
| `admin-front/src/pages/public/auth/login/index.tsx` | safeRedirect, redirect, payload, applySession, startResendCooldown, ... |
| `admin-front/src/pages/public/auth/reset-password/index.tsx` | submit, e |
| `admin-front/src/pages/public/not-found/index.tsx` | copyDiagnostics, diagnostics |
| `admin-front/src/pages/rails/index.tsx` | code, RailSummary, next, removeField, onClick, ... |
| `admin-front/src/pages/reconciliation/index.tsx` | changeRunResult, e, e, ReconciliationRunDetail, saveSourceEdit, ... |
| `admin-front/src/pages/reports/catalog/index.tsx` | response, query, autocomplete, source, dependentValues |
| `admin-front/src/pages/reports/chrome/index.tsx` | editRow, row |
| `admin-front/src/pages/reports/chrome/needs-migration/index.tsx` | row, value, fetchPrompt, result, row, ... |
| `admin-front/src/pages/reports/merchant-reports/index.tsx` | row, row, suspendStudio, row, escape, ... |
| `admin-front/src/pages/reports/needs-migration/index.tsx` | row, rows, page, promptUrl, payload, ... |
| `admin-front/src/pages/routes/components/RouteHealthDrawer.tsx` | health, load, RouteHealthData, overrideReason, activeOverride, ... |
| `admin-front/src/pages/routes/index.tsx` | row, columns, error, payload, lines, ... |
| `admin-front/src/pages/sandbox/fake-rails/index.tsx` | exportAccounts, onClick, escape, createAccount, value, ... |
| `admin-front/src/pages/sandbox/merchants/[id].tsx` | row, summary, seed, history, merchantId, ... |
| `admin-front/src/pages/sandbox/merchants/index.tsx` | e, exportSummary, e, escape, row, ... |
| `admin-front/src/pages/sandbox/overview/index.tsx` | data, load, exportSummary, summary, data, ... |
| `admin-front/src/pages/settings/checkout-help/index.tsx` | snapshot, response, ar, applyValue, payload, ... |
| `admin-front/src/pages/settings/platform/components/CommunicationTab.tsx` | channel, title, testSms, CommunicationStatus, settingKey, ... |
| `admin-front/src/pages/settings/platform/components/NewSettingDrawer.tsx` | props, error, search, customKey, t, ... |
| `admin-front/src/pages/settings/platform/components/SettingDetailDrawer.tsx` | entry, loadVersion, title, currentValue, editError, ... |
| `admin-front/src/pages/settings/platform/components/SettingRow.tsx` | t, action, action, title, SettingRow.setup, ... |
| `admin-front/src/pages/settings/platform/index.tsx` | value, previewBackup, error, payload, openKey, ... |
| `admin-front/src/pages/system/backups/index.tsx` | payload, drillKey, response, response, response, ... |
| `admin-front/src/pages/system/jobs-outbox/index.tsx` | response, refreshAll, copyMonitorSummary, loadSummary |
| `admin-front/src/pages/system/jobs-outbox/model.ts` | JobsOutboxSummary |
| `admin-front/src/pages/system/object-storage/index.tsx` | loadDetail, openDetail, id, response, url, ... |
| `admin-front/src/pages/transactions/components/InboundEventDrawer.tsx` | cause, id, copyDiagnostics, InboundEventDetail, footer, ... |
| `admin-front/src/pages/transactions/index.tsx` | snapshot, escape, value, value, Value, ... |
| `admin-front/src/pages/transactions/types.ts` | TransactionSummary, MerchantRef |
| `admin-front/src/pages/users/[id].tsx` | UserDetail, AuditRow, cause, rows, summary, ... |
| `admin-front/src/pages/users/index.tsx` | value, pendingApproval, nextAuthorities, roleChanged, item, ... |
| `admin-front/src/pages/wallets/[id].tsx` | reason, refreshAll, id, row, row, ... |
| `admin-front/src/pages/wallets/index.tsx` | submit, WalletSummary, Value, id, onFiltersChanged, ... |
| `admin-front/src/plugins/i18n.ts` | en, ar, pair, key, buildAppMessages |
| `admin-front/src/plugins/localization/index.ts` | t |
| `admin-front/src/printables/PrintableField/index.tsx` | handleClick |
| `admin-front/src/state/app/index.ts` | data, AppInfo, error, CommunicationStatus, response, ... |
| `admin-front/src/state/user/index.ts` | AdminUserInfo, options, previousId, getUserStateFromLocalStorage, error, ... |
| `admin-front/src/tables/DataPage/index.tsx` | load, e, params, payload, response, ... |
| `admin-front/src/tables/DataTable.tsx` | persistServerState |
| `admin-front/src/uiConfig.tsx` | navigate, text, to, copyText |
| `admin-front/src/utils/authorities.ts` | AdminRole |
| `admin-front/src/utils/common/index.ts` | text, copyToClipboard, successful, error, err, ... |
| `admin-front/src/utils/errors/extractor/index.ts` | error, extractApiErrorMessage, extracted |
| `admin-front/src/utils/reports/jsonSpec.ts` | downloadText, link, url, key, assetDataUrls, ... |
| `admin-front/src/utils/security/sessionToken.ts` | revokeServerSession, controller, response, token, url, ... |
| `admin-front/src/utils/snackBar/index.ts` | showSnackBar, SnackBarOptions, toneFor, type, opts |
| `admin-front/src/utils/xlsx/templateDownload.ts` | sheetName, headers, downloadXlsxFromCsvLines, downloadXlsxFromCsvText, sheet, ... |
| `backend-rs/tools/golden/check.ts` | left, index, line, firstDifference, right, ... |
| `backend-rs/tools/parity/normalize.test.ts` | headers, body, raw |
| `checkout-back/lib/requestLogger/index.ts` | key, redactSecrets, logger.detail, output, headers, ... |
| `checkout-back/test/checkout-zero-trust.test.ts` | path, body, post |
| `checkout-back/test/helpers/core.ts` | TestCore, pki, startTestCore, requests, port, ... |
| `checkout-back/test/helpers/upstream.ts` | response, _request, payload, respondJson, response, ... |
| `checkout-front/src/components/help/CheckoutHelpDrawer.tsx` | notifyReferenceCopied |
| `checkout-front/src/components/renderers/QrOrCodeRenderer.tsx` | e, build |
| `checkout-front/src/components/renderers/RedirectRenderer.tsx` | form, query, perform, target, allowed |
| `checkout-front/src/features/sandbox/SandboxCheckoutInspector.tsx` | loadMovements, payload, cause, cause, triggerSimulate, ... |
| `checkout-front/src/pages/pay/[linkKey]/index.tsx` | response, poller.fetchSnapshot |
| `checkout-front/src/plugins/i18n.ts` | buildAppMessages, key, ar, en, pair |
| `checkout-front/src/printables/PrintableField/index.tsx` | handleClick |
| `checkout-front/src/uiConfig.tsx` | text, navigate, copyText, to |
| `companion-app/src/features/tools/engine/ledger.ts` | key, expression, ledgerVariables, peek, key, ... |
| `companion-app/src/lib/data.ts` | lastReadingTarget, entries, first |
| `core-back/engine/academy/progress.ts` | raw, incoming, best, mergeGuideRead, catalog, ... |
| `core-back/engine/academy/types.ts` | ProgressPatch, OpenExamSession, PutProgressBody, ExamAttemptSummary, AcademyProgress |
| `core-back/engine/flow/NativeAdapterRegistry.ts` | clear |
| `core-back/engine/notifications/CommunicationTransport.ts` | response, message, timer, deliver, body, ... |
| `core-back/engine/reportStudio/merchantHostConfig.ts` | allowedColumns, source, allowed, models, relations, ... |
| `core-back/engine/reportStudio/seedDefaultChromeSpecs.ts` | seedDefaultChromeSpecs, createdByUserId, client |
| `core-back/engine/specImporter/SpecMaterializer.ts` | rawCredentials, parseImportRequest, value, record, key, ... |
| `core-back/engine/specImporter/SpecSimulator.ts` | flow, credential, outputValue, error, headers, ... |
| `core-back/engine/specImporter/specSchema.ts` | TestVectorSpecType |
| `core-back/generated/prisma/browser.ts` | DisputeAttachment, AmlRule, IncidentLink, ReconciliationItem, ReconciliationRun, ... |
| `core-back/generated/prisma/client.ts` | ReconciliationRun, Incident, IncidentLink, ReconciliationItem |
| `core-back/generated/prisma/models/Incident.ts` | IncidentModel |
| `core-back/generated/prisma/models/IncidentLink.ts` | IncidentLinkModel |
| `core-back/generated/prisma/models/ReconciliationItem.ts` | ReconciliationItemModel |
| `core-back/generated/prisma/models/ReconciliationRun.ts` | ReconciliationRunModel |
| `core-back/lib/env/index.ts` | result, issues, readEnvironment, parseEnvironment |
| `core-back/lib/reportEngineSdk/index.ts` | options, engine.buildChromeTranscript |
| `core-back/lib/reportEngineSdk/transcript/ChromeTranscriptBuilder.ts` | merchantMode, options, ChromeTranscriptResult, buildChromeAuthoringTranscript, generatedAtIso, ... |
| `core-back/lib/reportEngineSdk/transcript/ReportTranscriptBuilder.ts` | merchantMode, contractMarkdown |
| `core-back/lib/storageEngine/auditAndLogAdapters.ts` | canonical, row, stableJson, prevHash, keys, ... |
| `core-back/test/admin-slice/admin-rails-routes.test.ts` | route |
| `core-back/test/automation/kyb-expiry-cursor.test.ts` | error, message, meta |
| `core-back/test/backup-admin/backup-control-client.test.ts` | response, body, status, payload, sendJson |
| `core-back/test/edge-cases/catalog-140.test.ts` | text |
| `core-back/test/engine/api-consumer.test.ts` | body, status, jsonResponse |
| `core-back/test/engine/ledger.test.ts` | glAccount.findFirst, record |
| `core-back/test/engine/multipart-and-content-type.test.ts` | capture, consumerWith |
| `core-back/test/engine/step-executor.test.ts` | jsonResponse, body, status |
| `core-back/test/engine/suspense-settlement.test.ts` | snapshot, id, transactionRunner, value, callback, ... |
| `core-back/test/exhaustive/01-schema/check-constraints-and-triggers.test.ts` | base |
| `core-back/test/exhaustive/08-security-edge/stride-24-and-15-safeguards.test.ts` | body, jsonResponse, headers, status |
| `core-back/test/gaps/gap-015-018-regressions.test.ts` | merchant |
| `core-back/test/helpers/guardsFake.ts` | since, filter, segment, value, created, ... |
| `core-back/test/helpers/retentionFake.ts` | name, snapshot, error, name, db.$transaction, ... |
| `core-back/test/reportEngineSdk/AssetBundleValidator.test.ts` | name, zipOf, content, files, zip |
| `core-back/test/retention-worker.test.ts` | meta, message, error, meta, message, ... |
| `core-back/test/storage-engine/performance/ledger-query-pruning-and-accuracy.test.ts` | input, linesCreatedAt, entryId, insertRawEntry |
| `core-back/test/synthetic-seeder-realism.test.ts` | ctx, strip |
| `deploy/backup-daemon/src/artifactStore.ts` | delete, key |
| `deploy/backup-daemon/src/pgNativeEngine.ts` | key, manifest, keys, target, deleteBackup |
| `deploy/backup-daemon/src/restoreDrillRunner.ts` | buildAuditCanonicalPayload, record, row, stableJson, value, ... |
| `deploy/backup-daemon/src/util.ts` | record, stableJson, keys, value |
| `deploy/backup-daemon/test/helpers.ts` | content, initialFiles, path, constructor |
| `deploy/backup-daemon/test/storage.test.ts` | client.delete, key |
| `deploy/deploy.ts` | releaseDir, service, pm2Ecosystem, appDir, renderEnvFile, ... |
| `deploy/provisioners/backupEngineProvisioner.ts` | verifyBackupTargetCommands, managed, endpoint, hasS3, config, ... |
| `deploy/test-matrix/intensity.ts` | base, deepMerge, changed, value, key, ... |
| `deploy/test-matrix/topologies.ts` | renderEnvFile, env |
| `deploy/test/backupReliability.test.ts` | run, command, target |
| `deploy/test/frontendBuild.test.ts` | file, root, content, makeRepo, dir, ... |
| `deploy/test/testMatrix.test.ts` | saved, key, run, patch, withEnv, ... |
| `external-call::stdlib:@/router` | @/router |
| `external-call::stdlib:qrcode` | qrcode |
| `fake-rails-back/engine/crypto/FakeCryptoSigner.ts` | toPairs, payload, payload, filtered, mode, ... |
| `fake-rails-back/test/api.test.ts` | path, options, request |
| `fake-rails-back/test/security.test.ts` | call, extra, password, token, username, ... |
| `fake-rails-back/test/webhook-target.test.ts` | reference, webhookUrl, initiate |
| `fake-rails-front/src/components/RailChaosCard.tsx` | sync |
| `merchant-back/lib/requestLogger/index.ts` | payload, key, output, redactHeaders, headers, ... |
| `merchant-back/test/core-contract.test.ts` | contract, route, assertCorePayload, payload, field, ... |
| `merchant-back/test/core-forwarding.test.ts` | body, putJson, path, postJson, body, ... |
| `merchant-back/test/helpers/upstream.ts` | respondJson, response, _request, payload, jsonHandler, ... |
| `merchant-back/test/security-regressions.test.ts` | send, body, body, allowedCidrs, create, ... |
| `merchant-back/test/webhooks-forwarding.test.ts` | headers, send, method, path, body |
| `merchant-front/src/api/sandbox.ts` | SandboxPaymentRow, SandboxLinkRow, SandboxTokenRow |
| `merchant-front/src/components/guide/GuideCodeBlock.tsx` | copy, props, t, copy, GuideCodeBlock.setup |
| `merchant-front/src/layouts/default.tsx` | activator, default |
| `merchant-front/src/pages/applications/index.tsx` | submit, load, payload, response, e, ... |
| `merchant-front/src/pages/cashouts/index.tsx` | webCrypto, load, response, e, randomIntentKey, ... |
| `merchant-front/src/pages/credentials/index.tsx` | load, entries, save, message, payload, ... |
| `merchant-front/src/pages/dashboard/index.tsx` | e, load, response, Overview |
| `merchant-front/src/pages/developers/tokens/index.tsx` | response, response, load, e, token, ... |
| `merchant-front/src/pages/developers/webhooks/index.tsx` | message, response, row, sendTest, e, ... |
| `merchant-front/src/pages/disputes/index.tsx` | e, disputeId, attachment, downloadAttachment, body, ... |
| `merchant-front/src/pages/guide/index.tsx` | value, parsed, key, id, goTo, ... |
| `merchant-front/src/pages/links/index.tsx` | load, response, createLink, onClick, e, ... |
| `merchant-front/src/pages/onboarding/index.tsx` | file, load, withdraw, uploadDocument, emptyProfile, ... |
| `merchant-front/src/pages/payments/index.tsx` | payload, e, response, load |
| `merchant-front/src/pages/pos/index.tsx` | createScreen, createTerminal, message, e, headers.Value, ... |
| `merchant-front/src/pages/public/auth/forgot-password/index.tsx` | submit, e |
| `merchant-front/src/pages/public/auth/google-finish/index.tsx` | payload, e, session, finish, response |
| `merchant-front/src/pages/public/auth/login/index.tsx` | e, payload, response, loginWithGoogle, resend, ... |
| `merchant-front/src/pages/public/auth/register/index.tsx` | authorizationUrl, response, e, e, payload, ... |
| `merchant-front/src/pages/public/auth/reset-password/index.tsx` | e, submit |
| `merchant-front/src/pages/public/auth/verify-email/index.tsx` | e, resend, e, submit |
| `merchant-front/src/pages/reports/chrome/index.tsx` | blob, downloadTranscript, caught, downloadMigrationPrompt, previewHtml, ... |
| `merchant-front/src/pages/reports/chrome/needs-migration/index.tsx` | onClick, row, open |
| `merchant-front/src/pages/reports/index.tsx` | id, query, dependentValues, response, caught, ... |
| `merchant-front/src/pages/reports/needs-migration/index.tsx` | copyPrompt, url, row, onClick, Value, ... |
| `merchant-front/src/pages/reports/studio/index.tsx` | fileToBase64, id, downloadTranscript, response, runPreview, ... |
| `merchant-front/src/pages/sandbox/accounts/index.tsx` | openDetail, account, e, patch, account, ... |
| `merchant-front/src/pages/sandbox/applications/[id].tsx` | applicationId, load, e |
| `merchant-front/src/pages/sandbox/applications/index.tsx` | onClick, escape, exportSummary, e |
| `merchant-front/src/pages/sandbox/links/[id].tsx` | e, linkId, load |
| `merchant-front/src/pages/sandbox/links/index.tsx` | data, loadSummary, checkoutUrl, onClick, e, ... |
| `merchant-front/src/pages/sandbox/overview/index.tsx` | e, rows, exportSummary, load, e, ... |
| `merchant-front/src/pages/sandbox/payments/[id].tsx` | resolveDispute, label, refund, path, action, ... |
| `merchant-front/src/pages/sandbox/payments/index.tsx` | data, escape, onClick, row, loadSummary, ... |
| `merchant-front/src/pages/sandbox/tokens/index.tsx` | e, apps, row, row, revoke, ... |
| `merchant-front/src/pages/sandbox/wallets/[id].tsx` | mode, e, load, e, walletId, ... |
| `merchant-front/src/pages/sandbox/wallets/index.tsx` | data, e, escape, create, onClick, ... |
| `merchant-front/src/pages/statements/index.tsx` | exportStatement, index, now, response, response, ... |
| `merchant-front/src/pages/team/index.tsx` | authoritiesMap, e, load, save, payload, ... |
| `merchant-front/src/pages/wallets/index.tsx` | payload, payload, load, e, e, ... |
| `merchant-front/src/plugins/i18n.ts` | en, pair, buildAppMessages, key, ar |
| `merchant-front/src/printables/PrintableField/index.tsx` | handleClick |
| `merchant-front/src/state/app/index.ts` | error, response, data, loadAppStatus |
| `merchant-front/src/state/user/index.ts` | logout, setUserState, userData |
| `merchant-front/src/tables/DataPage/index.tsx` | payload, e, response, rawRows, params, ... |
| `merchant-front/src/tables/DataTable.tsx` | persistServerState |
| `merchant-front/src/uiConfig.tsx` | copyText, navigate, text, to |
| `merchant-front/src/utils/xlsx/tableHeadersToXlsxHeaders.ts` | headers, translatedHeaders, translateTableHeadersToXlsxHeader, th |
| `merchant-front/src/utils/xlsx/templateDownload.ts` | XlsxHeader |
| `packages/ui/src/data/json/jsonDiffModel.ts` | value, depth, ancestors, next, safeStringify, ... |
| `packages/ui/src/testing/governanceAudit.ts` | app, dirs, occurrences, primitives, findDuplicatedComponentDirs, ... |
| `tests/e2e/admin/academy-live.ts` | page, injectSession, session, locale |
| `tests/e2e/admin/backups.spec.ts` | status, json, body |
| `tests/e2e/admin/commerce-governance.spec.ts` | body, status, json |
| `tests/e2e/admin/create.spec.ts` | json, body, status |
| `tests/e2e/admin/finance.spec.ts` | json, body, status |
| `tests/e2e/admin/guide-context.spec.ts` | body, json, status |
| `tests/e2e/admin/guide-safeguard.spec.ts` | status, body, json |
| `tests/e2e/admin/jobs-outbox.spec.ts` | status, body, json |
| `tests/e2e/admin/merchants.spec.ts` | body, status, json |
| `tests/e2e/admin/object-storage-style.spec.ts` | status, json, body |
| `tests/e2e/admin/operator-cases.spec.ts` | status, json, body |
| `tests/e2e/admin/platform-settings.spec.ts` | json, body, status |
| `tests/e2e/admin/table-row-context-menu.spec.ts` | body, json, status |
| `tests/e2e/admin/ui-polish.spec.ts` | body, json, mockMerchantApi, status, page, ... |
| `tests/e2e/fixtures.ts` | mockApi, overrides, page |
| `tests/e2e/merchant/table-row-context-menu.spec.ts` | json, body, status |
| `tests/unit/helpers/i18nScan.ts` | missing, byCatalogue, analyse, merged, ar, ... |

## Connected Communities

- **test +225 dirs** (563 cross-edges)
- **builders/model +87 dirs** (149 cross-edges)
- **pages/kyb +49 dirs** (46 cross-edges)
- **test +67 dirs** (32 cross-edges)
- **components/reports +18 dirs** (18 cross-edges)
- **components/search +30 dirs** (11 cross-edges)
- **api/protected +17 dirs** (9 cross-edges)
- **core-back/lib +15 dirs** (8 cross-edges)
- **platform/components +26 dirs** (6 cross-edges)
- **ui/test +10 dirs** (6 cross-edges)
- **components/guide +52 dirs** (6 cross-edges)
- **test +36 dirs** (5 cross-edges)
- **backup-daemon/src +33 dirs** (5 cross-edges)
- **test/engine +11 dirs** (5 cross-edges)
- **tools/parity +25 dirs** (5 cross-edges)
- **builders/model +5 dirs** (4 cross-edges)
- **pages/credential-sets +2 dirs** (3 cross-edges)
- **builders/model +20 dirs** (3 cross-edges)
- **builders/model +1 dirs · summarizeSetting** (3 cross-edges)
- **tools/parity +11 dirs** (3 cross-edges)
- **deploy/lib +3 dirs** (2 cross-edges)
- **test +39 dirs** (2 cross-edges)
- **engine/academy +1 dirs · parseStoredProgress** (2 cross-edges)
- **test/automation +27 dirs** (2 cross-edges)
- **test +19 dirs** (1 cross-edges)
- **engine/apiConsumer +7 dirs** (1 cross-edges)
- **env · sameDatabaseEndpoint** (1 cross-edges)
- **engine/notifications +1 dirs · deliver · NotificationTransport** (1 cross-edges)
- **builders/model · resolveSettingNamespace** (1 cross-edges)
- **pages/operator-cases · OperatorCaseDetail** (1 cross-edges)
- **. +5 dirs** (1 cross-edges)
- **components/academy +2 dirs · AdminAcademyPage.setup** (1 cross-edges)
- **builders/model +2 dirs** (1 cross-edges)
- **engine/reportStudio +1 dirs · buildSchemaCatalog** (1 cross-edges)
- **builders/model · normalizeAssetMime** (1 cross-edges)
- **data/json +3 dirs** (1 cross-edges)
- **pages/merchants · MerchantDetail** (1 cross-edges)
- **routes/admin_writes +2 dirs · MerchantRecord** (1 cross-edges)
- **utils/security · isCookieSession** (1 cross-edges)
- **engine/specImporter · simulationSecretFor** (1 cross-edges)
- **layouts +2 dirs** (1 cross-edges)
- **test · createRow** (1 cross-edges)
- **api/internal +70 dirs** (1 cross-edges)
- **api · coreForward** (1 cross-edges)
- **pages/merchants · errorCodeOf** (1 cross-edges)
- **pages/wallets · renderShards** (1 cross-edges)
- **tools/parity +7 dirs** (1 cross-edges)
- **tools/engine · parsePrimary** (1 cross-edges)
- **pages/kyb · KybDocumentDetail** (1 cross-edges)
- **deploy/lib +6 dirs** (1 cross-edges)
- **. +2 dirs · repeatTableHeaders** (1 cross-edges)
- **. +10 dirs** (1 cross-edges)
- **. +4 dirs · uploadXlsxFromHeadersAndData** (1 cross-edges)
- **errors/extractor · extractApiError · index (17)** (1 cross-edges)
- **system/object-storage · value · index (24)** (1 cross-edges)
- **api · sandboxPut** (1 cross-edges)
- **pages/join-requests · JoinRequestDetail** (1 cross-edges)
- **ui/test +1 dirs · dispatchEvent** (1 cross-edges)
- **unit/helpers** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1202")
explore(operation:"context", task:"understand e2e/admin +191 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
