---
name: gortex-builders-model-87-dirs
description: "Work in the builders/model +87 dirs area — 1153 symbols across 126 files (61% cohesion)"
---

# builders/model +87 dirs

1153 symbols | 126 files | 61% cohesion

## When to Use

Use this skill when working on files in:
- ``
- `admin-back/api/contract.ts`
- `admin-back/api/protected/settings.ts`
- `admin-back/lib/coreInternalClient.ts`
- `admin-back/lib/corePools.ts`
- `admin-back/lib/env/index.ts`
- `admin-back/lib/security/sessionCookie.ts`
- `admin-front/src/components/builders/CostModelBuilder.tsx`
- `admin-front/src/components/builders/MaintenanceWindowsBuilder.tsx`
- `admin-front/src/components/builders/ParserConfigBuilder.tsx`
- `admin-front/src/components/builders/model/amlRules.ts`
- `admin-front/src/components/builders/model/costModel.ts`
- `admin-front/src/components/builders/model/jsonTree.ts`
- `admin-front/src/components/builders/model/maintenanceWindows.ts`
- `admin-front/src/components/builders/model/parserConfig.ts`
- `admin-front/src/components/builders/model/settingsSchemas.ts`
- `admin-front/src/components/gateway-wizard/StepClientAction.tsx`
- `admin-front/src/components/gateway-wizard/StepEnvironments.tsx`
- `admin-front/src/components/gateway-wizard/StepIdentity.tsx`
- `admin-front/src/components/guide/GuideMarkdown.tsx`
- `admin-front/src/components/guide/MarkdownView.tsx`
- `admin-front/src/components/guide/markdownRefs.ts`
- `admin-front/src/components/guide/widgets/CryptoLab.tsx`
- `admin-front/src/components/guide/widgets/engine/ledger.ts`
- `admin-front/src/components/reports/AuthorityOverrideModal.tsx`
- `admin-front/src/components/reports/JsonSpecEditor.tsx`
- `admin-front/src/components/search/localCommands.ts`
- `admin-front/src/components/search/targets.ts`
- `admin-front/src/composables/useOpenQuery.ts`
- `admin-front/src/lib/reportEngineSdk/print/ClientVectorPdfExporter.ts`
- `admin-front/src/pages/credential-sets/model.ts`
- `admin-front/src/pages/disputes/evidenceModel.ts`
- `admin-front/src/pages/finance/pricing/commissionTiers.ts`
- `admin-front/src/pages/finance/pricing/index.tsx`
- `admin-front/src/pages/gateways/ai-import/index.tsx`
- `admin-front/src/pages/gateways/index.tsx`
- `admin-front/src/pages/join-requests/[id].tsx`
- `admin-front/src/pages/kyb/components/KybActionDialog.tsx`
- `admin-front/src/pages/merchants/[id].tsx`
- `admin-front/src/pages/merchants/components/MerchantActionDialog.tsx`
- `admin-front/src/pages/merchants/components/MerchantEditDialog.tsx`
- `admin-front/src/pages/merchants/components/MerchantResourceTable.tsx`
- `admin-front/src/pages/merchants/components/ReasonModal.tsx`
- `admin-front/src/pages/merchants/ownerForm.ts`
- `admin-front/src/pages/merchants/revalidation.ts`
- `admin-front/src/pages/operator-cases/[id].tsx`
- `admin-front/src/pages/operator-cases/inquiries/index.tsx`
- `admin-front/src/pages/public/auth/accept-invitation/index.tsx`
- `admin-front/src/pages/rails/index.tsx`
- `admin-front/src/pages/routes/index.tsx`
- `admin-front/src/pages/settings/checkout-help/index.tsx`
- `admin-front/src/pages/settings/platform/index.tsx`
- `admin-front/src/utils/backupsGuard.ts`
- `admin-front/src/utils/privacy.ts`
- `backend-rs/tools/codegen/lib/prisma.ts`
- `backend-rs/tools/route-inventory/index.ts`
- `checkout-back/lib/coreInternalClient.ts`
- `checkout-back/lib/env/index.ts`
- `checkout-front/src/components/help/CheckoutHelpDrawer.tsx`
- `checkout-front/src/components/help/PerRailInstructionsBanner.tsx`
- `checkout-front/src/utils/redirect.ts`
- `checkout-front/src/utils/security/deepLink.ts`
- `companion-app/scripts/release-content.ts`
- `companion-app/src/features/tools/engine/ledger.ts`
- `companion-app/src/lib/markdown.ts`
- `core-back/api/internal/checkout.ts`
- `core-back/engine/guards/MerchantScreeningService.ts`
- `core-back/engine/specImporter/specSchema.ts`
- `core-back/engine/workers/productionRuntime.ts`
- `core-back/generated/prisma/browser.ts`
- `core-back/generated/prisma/client.ts`
- `core-back/generated/prisma/models/VelocityRule.ts`
- `core-back/lib/communication/settingsWrite.ts`
- `core-back/lib/db/waitBudgets.ts`
- `core-back/lib/env/index.ts`
- `core-back/lib/kybScanner.ts`
- `core-back/lib/objectStorageSdk/blobStore.ts`
- `core-back/lib/objectStorageSdk/crypto.ts`
- `core-back/lib/objectStorageSdk/index.ts`
- `core-back/lib/reportEngineSdk/compiler/InputFormZodCompiler.ts`
- `core-back/prisma/syntheticSeeder/generators/03_gatewayLifecycleGenerator.ts`
- `core-back/scripts/createAdminPlan.ts`
- `core-back/scripts/devUsersPlan.ts`
- `core-back/test/exhaustive/_harness.ts`
- `deploy/backup-daemon/src/artifactStore.ts`
- `deploy/backup-daemon/src/backupEngine.ts`
- `deploy/backup-daemon/src/config.ts`
- `deploy/backup-daemon/src/cryptoEnvelope.ts`
- `deploy/backup-daemon/src/objectStorageBackup.ts`
- `deploy/backup-daemon/src/shared/blobStore.ts`
- `deploy/backup-daemon/src/shared/crypto.ts`
- `deploy/backup-daemon/src/walNames.ts`
- `deploy/backup-daemon/test/lab/two-host.lab.test.ts`
- `deploy/backup-daemon/test/live-pg18-pitr.test.ts`
- `deploy/lib/configSchema.ts`
- `deploy/lib/hostPlanner.ts`
- `deploy/lib/pkiManager.ts`
- `deploy/lib/preflight.ts`
- `deploy/object-storage-daemon/src/config.ts`
- `deploy/object-storage-daemon/src/shared/blobStore.ts`
- `deploy/stress/cli.ts`
- `deploy/test-matrix/cli.ts`
- `fake-rails-back/api/control/index.ts`
- `fake-rails-back/lib/security/index.ts`
- `fake-rails-front/src/utils/security.ts`
- `merchant-back/lib/coreInternalClient.ts`
- `merchant-back/lib/env/index.ts`
- `merchant-back/lib/security/sessionCookie.ts`
- `merchant-front/src/components/guide/GuideMarkdown.tsx`
- `merchant-front/src/lib/reportEngineSdk/print/ClientVectorPdfExporter.ts`
- `merchant-front/src/pages/sandbox/accounts/index.tsx`
- `merchant-front/src/pages/sandbox/links/index.tsx`
- `merchant-front/src/pages/sandbox/tokens/index.tsx`
- `merchant-front/src/pages/team/index.tsx`
- `merchant-front/src/utils/security/amount.ts`
- `packages/ui/src/actions/PgButton.tsx`
- `packages/ui/src/actions/PgFeedbackAtoms.tsx`
- `packages/ui/src/actions/PgIcon.tsx`
- `packages/ui/src/data/table/filters.ts`
- `packages/ui/src/feedback/PgStateView.tsx`
- `packages/ui/src/lib/theme.ts`
- `packages/ui/src/overlays/PgDetailsDialog.tsx`
- `packages/ui/src/testing/governanceAudit.ts`
- `scripts/migrate-to-pg-ui.ts`
- `scripts/overhaul-guide-and-academy-clarity.ts`
- `scripts/project-design/build.ts`

## Key Files

| File | Symbols |
|------|---------|
| `` | trim, split, isInteger, lastIndexOf |
| `admin-back/api/contract.ts` | value, entries, trimmed, settings, key, ... |
| `admin-back/api/protected/settings.ts` | body, _req, bodyFrom |
| `admin-back/lib/coreInternalClient.ts` | lsn, consistencyHeader |
| `admin-back/lib/corePools.ts` | requireSandboxCoreBackUrls, urls |
| `admin-back/lib/env/index.ts` | urls, fallback, raw, entries, raw, ... |
| `admin-back/lib/security/sessionCookie.ts` | req, header, value, index, part, ... |
| `admin-front/src/components/builders/CostModelBuilder.tsx` | form, firstCostError, translate, first |
| `admin-front/src/components/builders/MaintenanceWindowsBuilder.tsx` | t, patchRow, MaintenanceWindowsBuilder.setup, props |
| `admin-front/src/components/builders/ParserConfigBuilder.tsx` | firstParserError, form, first, translate |
| `admin-front/src/components/builders/model/amlRules.ts` | trimmed, errors, text, entryOf, AmlParamError, ... |
| `admin-front/src/components/builders/model/costModel.ts` | labels, text, options, text, money, ... |
| `admin-front/src/components/builders/model/jsonTree.ts` | out, seen, isBlank, uniqueStrings, text, ... |
| `admin-front/src/components/builders/model/maintenanceWindows.ts` | position, blankMaintenanceWindow, MaintenanceWindowError, valid, sorted, ... |
| `admin-front/src/components/builders/model/parserConfig.ts` | code, seen, validateParserConfig, ParserConfigError, logical, ... |
| `admin-front/src/components/builders/model/settingsSchemas.ts` | list, clean, out, text, buildSettingValue, ... |
| `admin-front/src/components/gateway-wizard/StepClientAction.tsx` | stringToList, value |
| `admin-front/src/components/gateway-wizard/StepEnvironments.tsx` | value, stringToList |
| `admin-front/src/components/gateway-wizard/StepIdentity.tsx` | value, stringToList |
| `admin-front/src/components/guide/GuideMarkdown.tsx` | trimmed, line, withoutEnd, inner, splitTableRow |
| `admin-front/src/components/guide/MarkdownView.tsx` | buffer, extracted, codeLine, match, tray, ... |
| `admin-front/src/components/guide/markdownRefs.ts` | match, cursor, createRefTokenRegex, matches, residue, ... |
| `admin-front/src/components/guide/widgets/CryptoLab.tsx` | value, separator, fields, key, line, ... |
| `admin-front/src/components/guide/widgets/engine/ledger.ts` | consumed, tokens, tokenize, whitespace, match, ... |
| `admin-front/src/components/reports/AuthorityOverrideModal.tsx` | authorities, touched, submit, submit, justification, ... |
| `admin-front/src/components/reports/JsonSpecEditor.tsx` | download, hasText, toolbar |
| `admin-front/src/components/search/localCommands.ts` | routeName, title, normalizeNavigationItem, item |
| `admin-front/src/components/search/targets.ts` | rawQuery, item, merchantId, resolveTarget, routeName, ... |
| `admin-front/src/composables/useOpenQuery.ts` | TRecord, getId, options, paramKey, defaultGetId, ... |
| `admin-front/src/lib/reportEngineSdk/print/ClientVectorPdfExporter.ts` | contentMarginBottom, contentMarginTop, buildPagedMediaHtmlDocument, hasHeader, params, ... |
| `admin-front/src/pages/credential-sets/model.ts` | draft, toCreatePayload, validateCreateDraft, draft, first, ... |
| `admin-front/src/pages/disputes/evidenceModel.ts` | field, urls, filled, EvidenceError, form, ... |
| `admin-front/src/pages/finance/pricing/commissionTiers.ts` | previous, withoutBlankTiers, errors, tiersToApi, rows, ... |
| `admin-front/src/pages/finance/pricing/index.tsx` | commissionSummaryResponse, money, commissionPayload, e, saveVelocity, ... |
| `admin-front/src/pages/gateways/ai-import/index.tsx` | candidates, shape, data, extractRepairPrompt, RepairPromptErrorShape, ... |
| `admin-front/src/pages/gateways/index.tsx` | payload, response, e, createGateway |
| `admin-front/src/pages/join-requests/[id].tsx` | clean, saveReview, cause, saveOwner, value, ... |
| `admin-front/src/pages/kyb/components/KybActionDialog.tsx` | cause, url, submit |
| `admin-front/src/pages/merchants/[id].tsx` | cashoutHeaders.Value |
| `admin-front/src/pages/merchants/components/MerchantActionDialog.tsx` | cause, submit |
| `admin-front/src/pages/merchants/components/MerchantEditDialog.tsx` | value, originalHolder, emptyForm, value, add, ... |
| `admin-front/src/pages/merchants/components/MerchantResourceTable.tsx` | focusLoadedReference, normalizeReference, match, target, rows, ... |
| `admin-front/src/pages/merchants/components/ReasonModal.tsx` | submit |
| `admin-front/src/pages/merchants/ownerForm.ts` | percent, form, form, nameEn, errors, ... |
| `admin-front/src/pages/merchants/revalidation.ts` | form, buildRevalidationBody |
| `admin-front/src/pages/operator-cases/[id].tsx` | e, proposeResolution |
| `admin-front/src/pages/operator-cases/inquiries/index.tsx` | term, raw, readSearchQuery, value |
| `admin-front/src/pages/public/auth/accept-invitation/index.tsx` | e, submit |
| `admin-front/src/pages/rails/index.tsx` | footer, logoChanged, form, e, saved, ... |
| `admin-front/src/pages/routes/index.tsx` | row, headers.Value, text, headers.value |
| `admin-front/src/pages/settings/checkout-help/index.tsx` | save, trimmed, message, e, value |
| `admin-front/src/pages/settings/platform/index.tsx` | footer |
| `admin-front/src/utils/backupsGuard.ts` | max, isPlausibleCron, PolicyValidation, ints, PolicyValue, ... |
| `admin-front/src/utils/privacy.ts` | value, domain, head, maskEmail, email, ... |
| `backend-rs/tools/codegen/lib/prisma.ts` | escaped, depth, inString, current, statement, ... |
| `backend-rs/tools/route-inventory/index.ts` | piece, spec, namespace, extractImports, trimmed, ... |
| `checkout-back/lib/coreInternalClient.ts` | lsn, consistencyHeader |
| `checkout-back/lib/env/index.ts` | parseCoreBackUrls, sandboxCoreBackUrls, normalized, entries, fallback, ... |
| `checkout-front/src/components/help/CheckoutHelpDrawer.tsx` | nonEmpty, trimmed, values, value |
| `checkout-front/src/components/help/PerRailInstructionsBanner.tsx` | nonEmpty, values |
| `checkout-front/src/utils/redirect.ts` | url, parseAbsolute |
| `checkout-front/src/utils/security/deepLink.ts` | safeDeepLink, url, parsed, schemes |
| `companion-app/scripts/release-content.ts` | separator, key, value, line, loadEnvFile |
| `companion-app/src/features/tools/engine/ledger.ts` | match, consumed, token, expression, whitespace, ... |
| `companion-app/src/lib/markdown.ts` | CollectedRef, line, env, trimmed, inner, ... |
| `core-back/api/internal/checkout.ts` | header, request, edgeReportedClientIp |
| `core-back/engine/guards/MerchantScreeningService.ts` | ownerIdentifier, decrypted |
| `core-back/engine/specImporter/specSchema.ts` | optionalTrimmed, trimmed, decimalString, max, max, ... |
| `core-back/engine/workers/productionRuntime.ts` | configured, resolveCertificateFiles |
| `core-back/generated/prisma/browser.ts` | VelocityRule |
| `core-back/generated/prisma/client.ts` | VelocityRule |
| `core-back/generated/prisma/models/VelocityRule.ts` | VelocityRuleModel |
| `core-back/lib/communication/settingsWrite.ts` | value, raw, isMask, value, source, ... |
| `core-back/lib/db/waitBudgets.ts` | transactionMaxWaitMs, raw, value, positiveIntFromEnv, fallback, ... |
| `core-back/lib/env/index.ts` | filePath, label |
| `core-back/lib/kybScanner.ts` | port, text, separator, parseClamdEndpoint, value |
| `core-back/lib/objectStorageSdk/blobStore.ts` | BlobStoreEnvConfig, createBlobStoreFromEnv, config, coreNodeCount, daemonUrl, ... |
| `core-back/lib/objectStorageSdk/crypto.ts` | entry, version, activeVer, buf, InMemoryKeyProvider, ... |
| `core-back/lib/objectStorageSdk/index.ts` | options, prisma, workerClient, createObjectStorageSdk, stagingTtlMs, ... |
| `core-back/lib/reportEngineSdk/compiler/InputFormZodCompiler.ts` | itemSchema, v, allowed, isUuid, schema, ... |
| `core-back/prisma/syntheticSeeder/generators/03_gatewayLifecycleGenerator.ts` | fakeRailsHosts |
| `core-back/scripts/createAdminPlan.ts` | value, env, next, validatePassword, error, ... |
| `core-back/scripts/devUsersPlan.ts` | next, emails, value, normalizedCheckerEmail, normalizedMerchantEmail, ... |
| `core-back/test/exhaustive/_harness.ts` | depth, cursor, bracketDepth, char, current, ... |
| `deploy/backup-daemon/src/artifactStore.ts` | parseBucketSpec, bucket, stripped, rest, ParsedBucket, ... |
| `deploy/backup-daemon/src/backupEngine.ts` | pieces, raw, portValue, stdout, parseReplicaNodes, ... |
| `deploy/backup-daemon/src/config.ts` | config, value, emptyToUndefined, parseCsv, value, ... |
| `deploy/backup-daemon/src/cryptoEnvelope.ts` | constructor, command, args |
| `deploy/backup-daemon/src/objectStorageBackup.ts` | key, available, hexPart, versionPart, version, ... |
| `deploy/backup-daemon/src/shared/blobStore.ts` | createBlobStore, config, daemonUrl, BlobStoreEnvConfig, createBlobStoreFromEnv, ... |
| `deploy/backup-daemon/src/shared/crypto.ts` | buf, fromEnv, version, available, entry, ... |
| `deploy/backup-daemon/src/walNames.ts` | lag, failed, number, current, parseWalArchiveStatus, ... |
| `deploy/backup-daemon/test/lab/two-host.lab.test.ts` | binary, args, result, command, which, ... |
| `deploy/backup-daemon/test/live-pg18-pitr.test.ts` | binary, which, args, allowFail, run, ... |
| `deploy/lib/configSchema.ts` | line, hash, config, eq, coreNodes, ... |
| `deploy/lib/hostPlanner.ts` | config, role, buildComputeFirewall, storageEnabled, context, ... |
| `deploy/lib/pkiManager.ts` | sans, notAfter, certPath, expiresInDays, expiresAt, ... |
| `deploy/lib/preflight.ts` | current, line, buffer, splitSections, flush, ... |
| `deploy/object-storage-daemon/src/config.ts` | ObjectStorageDaemonConfig, allowedClientCns, tlsCaCertPath, tlsServerCertPath, explicitRequire, ... |
| `deploy/object-storage-daemon/src/shared/blobStore.ts` | createBlobStore, coreNodeCount, createBlobStoreFromEnv, daemonUrl, BlobStoreEnvConfig, ... |
| `deploy/stress/cli.ts` | head, commit, dirty |
| `deploy/test-matrix/cli.ts` | gitCommit, dirty, result |
| `fake-rails-back/api/control/index.ts` | expected, supplied, controlGuard, _response, next, ... |
| `fake-rails-back/lib/security/index.ts` | prefix, entry, family, list, address, ... |
| `fake-rails-front/src/utils/security.ts` | u, value, toOrigin |
| `merchant-back/lib/coreInternalClient.ts` | lsn, consistencyHeader |
| `merchant-back/lib/env/index.ts` | raw, raw, parsed, entry, fallback, ... |
| `merchant-back/lib/security/sessionCookie.ts` | req, part, value, index, readSessionCookie, ... |
| `merchant-front/src/components/guide/GuideMarkdown.tsx` | inner, splitTableRow, trimmed, withoutEnd, line |
| `merchant-front/src/lib/reportEngineSdk/print/ClientVectorPdfExporter.ts` | renderedHeaderHtml, dir, buildPagedMediaHtmlDocument, contentMarginBottom, renderedFooterHtml, ... |
| `merchant-front/src/pages/sandbox/accounts/index.tsx` | create, e |
| `merchant-front/src/pages/sandbox/links/index.tsx` | e, create |
| `merchant-front/src/pages/sandbox/tokens/index.tsx` | e, create, result |
| `merchant-front/src/pages/team/index.tsx` | footer, submitDisabled |
| `merchant-front/src/utils/security/amount.ts` | value, v, isValidPositiveAmount |
| `packages/ui/src/actions/PgButton.tsx` | color, danger, variant, input, resolveButtonVariant |
| `packages/ui/src/actions/PgFeedbackAtoms.tsx` | legacy, color, value, normalize, legacy, ... |
| `packages/ui/src/actions/PgIcon.tsx` | first, slotText, color, resolveIconColor, value, ... |
| `packages/ui/src/data/table/filters.ts` | filterToQuery, value, filters, to, value, ... |
| `packages/ui/src/feedback/PgStateView.tsx` | record, extractErrorMessage, value, key, nested, ... |
| `packages/ui/src/lib/theme.ts` | value, name, fallback, readToken |
| `packages/ui/src/overlays/PgDetailsDialog.tsx` | value, hasValue |
| `packages/ui/src/testing/governanceAudit.ts` | snippetAt, source, offset, start, end, ... |
| `scripts/migrate-to-pg-ui.ts` | rewriteImportNames, source, statement, clause, named, ... |
| `scripts/overhaul-guide-and-academy-clarity.ts` | title, words, trimmed, colon, shortArticleLabel |
| `scripts/project-design/build.ts` | migration, sourceLines, lines, lines, lines, ... |

## Connected Communities

- **test +225 dirs** (110 cross-edges)
- **e2e/admin +191 dirs** (69 cross-edges)
- **components/guide +52 dirs** (23 cross-edges)
- **tools/parity +25 dirs** (23 cross-edges)
- **test +19 dirs** (20 cross-edges)
- **api/protected +17 dirs** (16 cross-edges)
- **test +67 dirs** (15 cross-edges)
- **components/search +30 dirs** (14 cross-edges)
- **. +6 dirs · parseModels** (6 cross-edges)
- **builders/model +20 dirs** (6 cross-edges)
- **deploy/lib +3 dirs** (5 cross-edges)
- **test +39 dirs** (5 cross-edges)
- **builders/model +5 dirs** (3 cross-edges)
- **backup-daemon/src · archiveLagBytes** (3 cross-edges)
- **. +9 dirs** (3 cross-edges)
- **core-back/lib +15 dirs** (3 cross-edges)
- **src/lib · createMarkdown** (3 cross-edges)
- **components/guide · createMarkdown** (3 cross-edges)
- **objectStorageSdk +5 dirs** (2 cross-edges)
- **builders/model · utcInputToIso** (2 cross-edges)
- **pages/kyb +49 dirs** (2 cross-edges)
- **. +4 dirs · patchMigrationSql** (2 cross-edges)
- **pages/merchants · MerchantDetail** (1 cross-edges)
- **env · loadEnv · index (19) #1** (1 cross-edges)
- **env · loadEnv · index (19) #2** (1 cross-edges)
- **test +36 dirs** (1 cross-edges)
- **components/guide +2 dirs** (1 cross-edges)
- **env · loadEnv · index (19) #3** (1 cross-edges)
- **platform/components +26 dirs** (1 cross-edges)
- **builders/model +3 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1892")
explore(operation:"context", task:"understand builders/model +87 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
