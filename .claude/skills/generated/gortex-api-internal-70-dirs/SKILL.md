---
name: gortex-api-internal-70-dirs
description: "Work in the api/internal +70 dirs area — 3975 symbols across 172 files (86% cohesion)"
---

# api/internal +70 dirs

3975 symbols | 172 files | 86% cohesion

## When to Use

Use this skill when working on files in:
- `admin-back/api/forward.ts`
- `admin-back/api/protected/academy.ts`
- `admin-back/api/public/auth.ts`
- `admin-back/lib/coreInternalClient.ts`
- `admin-back/lib/error/index.ts`
- `admin-back/lib/requestLogger/index.ts`
- `admin-back/lib/security/index.ts`
- `admin-back/lib/zReady/index.ts`
- `admin-back/test/admin-surface.test.ts`
- `admin-front/public/report-engine/paged-preview-bridge.js`
- `admin-front/src/components/academy/useAcademyProgress.ts`
- `admin-front/src/pages/join-requests/new.tsx`
- `checkout-back/api/public/inbound.ts`
- `checkout-back/lib/coreInternalClient.ts`
- `checkout-back/lib/security/index.ts`
- `core-back/api/internal/academy.ts`
- `core-back/api/internal/admin.ts`
- `core-back/api/internal/adminCommerce.ts`
- `core-back/api/internal/adminLedger.ts`
- `core-back/api/internal/adminOperations.ts`
- `core-back/api/internal/adminReportEngine.ts`
- `core-back/api/internal/adminSliceHelpers.ts`
- `core-back/api/internal/adminSystem.ts`
- `core-back/api/internal/backups.ts`
- `core-back/api/internal/checkout.ts`
- `core-back/api/internal/json.ts`
- `core-back/api/internal/ledgerLines.ts`
- `core-back/api/internal/merchant.ts`
- `core-back/api/internal/merchantReportEngine.ts`
- `core-back/api/internal/objectStorage.ts`
- `core-back/api/internal/reconciliationUpload.ts`
- `core-back/api/internal/reportPreviewPolicy.ts`
- `core-back/api/internal/sandboxControl.ts`
- `core-back/api/middleware/authDoubleCheck.ts`
- `core-back/api/middleware/makerCheckerGuard.ts`
- `core-back/engine/academy/certificate.ts`
- `core-back/engine/apiConsumer/ConsumerRegistry.ts`
- `core-back/engine/compliance/OperatorCaseSink.ts`
- `core-back/engine/compliance/incidents.ts`
- `core-back/engine/compliance/reporting/ReportGenerationService.ts`
- `core-back/engine/compliance/reporting/baselineSchemas.ts`
- `core-back/engine/compliance/tippingOff.ts`
- `core-back/engine/crypto/Vault.ts`
- `core-back/engine/db/repositories.ts`
- `core-back/engine/flow/NativeAdapterRegistry.ts`
- `core-back/engine/flow/VisibleRailsCatalog.ts`
- `core-back/engine/flow/VisibleRailsResolver.ts`
- `core-back/engine/governance/GovernanceExecution.ts`
- `core-back/engine/guards/AttemptGuardPipeline.ts`
- `core-back/engine/ledger/InvariantVerifier.ts`
- `core-back/engine/ledger/commissionNetting.ts`
- `core-back/engine/ledger/ledgerAlerts.ts`
- `core-back/engine/notifications/CommunicationTransport.ts`
- `core-back/engine/rails/FakeRailsControlClient.ts`
- `core-back/engine/reportStudio/assetStorage.ts`
- `core-back/engine/reportStudio/merchantHostConfig.ts`
- `core-back/engine/reportStudio/merchantReportEngine.ts`
- `core-back/engine/reportStudio/reconcileChromeDefaults.ts`
- `core-back/engine/routeHealth/RouteHealthProbeService.ts`
- `core-back/engine/routeHealth/override.ts`
- `core-back/engine/routeHealth/policy.ts`
- `core-back/engine/runtime/callbackVerifier.ts`
- `core-back/engine/runtime/contextCipher.ts`
- `core-back/engine/runtime/index.ts`
- `core-back/engine/runtime/platform.ts`
- `core-back/engine/runtime/slotStore.ts`
- `core-back/engine/workers/BackgroundJobHandlers.ts`
- `core-back/engine/workers/KybExpiryWorker.ts`
- `core-back/engine/workers/OutboxNotificationWorker.ts`
- `core-back/engine/workers/PlatformMonitorWorker.ts`
- `core-back/engine/workers/communicationMonitorChecks.ts`
- `core-back/engine/workers/productionRuntime.ts`
- `core-back/generated/prisma/internal/prismaNamespace.ts`
- `core-back/lib/approvalQueue.ts`
- `core-back/lib/audit/writeAudit.ts`
- `core-back/lib/auth/emailVerification.ts`
- `core-back/lib/auth/googleOAuth.ts`
- `core-back/lib/auth/index.ts`
- `core-back/lib/auth/merchantAuthorities.ts`
- `core-back/lib/auth/mfaChallenges.ts`
- `core-back/lib/auth/passwordReset.ts`
- `core-back/lib/auth/revocation.ts`
- `core-back/lib/auth/sharedState.ts`
- `core-back/lib/auth/throttle.ts`
- `core-back/lib/auth/uiAuthorities.ts`
- `core-back/lib/commerceStatus.ts`
- `core-back/lib/commissionNotifications.ts`
- `core-back/lib/communication/notices.ts`
- `core-back/lib/communication/policy.ts`
- `core-back/lib/communication/settings.ts`
- `core-back/lib/communication/settingsWrite.ts`
- `core-back/lib/communication/templates.ts`
- `core-back/lib/communication/testDelivery.ts`
- `core-back/lib/contentDisposition.ts`
- `core-back/lib/error/index.ts`
- `core-back/lib/executionPlane.ts`
- `core-back/lib/globalSearch.ts`
- `core-back/lib/joinRequestOnboarding.ts`
- `core-back/lib/kybNotifications.ts`
- `core-back/lib/kybReview.ts`
- `core-back/lib/kybScan.ts`
- `core-back/lib/listQuery.ts`
- `core-back/lib/merchantOps.ts`
- `core-back/lib/objectStorageSdk/crypto.ts`
- `core-back/lib/objectStorageSdk/index.ts`
- `core-back/lib/objectStorageSdk/runtime.ts`
- `core-back/lib/objectStorageSdk/types.ts`
- `core-back/lib/operatorCases.ts`
- `core-back/lib/operatorCases/caseCatalog.ts`
- `core-back/lib/operatorCases/caseService.ts`
- `core-back/lib/realtimeBus.ts`
- `core-back/lib/reportEngineSdk/compatibility/chromeCompatibility.ts`
- `core-back/lib/reportEngineSdk/compatibility/reportCompatibility.ts`
- `core-back/lib/reportEngineSdk/migrations/buildMigrationPrompt.ts`
- `core-back/lib/reportEngineSdk/migrations/reportMigrationRegistry.ts`
- `core-back/lib/reportEngineSdk/specHash.ts`
- `core-back/lib/reportEngineSdk/version.ts`
- `core-back/lib/reportingCurrency.ts`
- `core-back/lib/staffInvitation.ts`
- `core-back/lib/storageEngine/backupControlClient.ts`
- `core-back/lib/storageEngine/index.ts`
- `core-back/lib/storageEngine/leaderElection.ts`
- `core-back/lib/storageEngine/shardBalances.ts`
- `core-back/lib/xlsx/template.ts`
- `core-back/prisma/seed.ts`
- `core-back/prisma/seedBlueprints.ts`
- `core-back/prisma/seedFakeRails.ts`
- `core-back/prisma/seedGuides.ts`
- `core-back/scripts/backfillOperatorCases.ts`
- `core-back/scripts/create-admin.ts`
- `core-back/scripts/seedOperatorCaseShowcase.ts`
- `core-back/test/admin-commerce.test.ts`
- `core-back/test/aml-resolution-finalization.test.ts`
- `core-back/test/automation/commission-netting.test.ts`
- `core-back/test/automation/deadline-worker.test.ts`
- `core-back/test/automation/expiry-housekeeping.test.ts`
- `core-back/test/automation/expiry-notice.test.ts`
- `core-back/test/automation/join-request-expiry.test.ts`
- `core-back/test/automation/kyb-expiry-cursor.test.ts`
- `core-back/test/automation/kyb-scan.test.ts`
- `core-back/test/automation/regulatory-reports.test.ts`
- `core-back/test/backup-admin/backup-admin-routes.test.ts`
- `core-back/test/compliance-input-validation.test.ts`
- `core-back/test/content-disposition.test.ts`
- `core-back/test/e2e/postgres-payment.test.ts`
- `core-back/test/edge-cases/catalog-140.test.ts`
- `core-back/test/edge-cases/helpers.ts`
- `core-back/test/exhaustive/02-ledger/property-fuzzer-10k.test.ts`
- `core-back/test/exhaustive/05-api-matrix/list-query-filters-all-27-endpoints.test.ts`
- `core-back/test/exhaustive/05-api-matrix/mtls-channel-isolation.test.ts`
- `core-back/test/exhaustive/_harness.ts`
- `core-back/test/gaps/gap-015-018-regressions.test.ts`
- `core-back/test/gateway-rollback-go-live.test.ts`
- `core-back/test/helpers/backgroundJobFake.ts`
- `core-back/test/ledger-checkpoint-worker.test.ts`
- `core-back/test/regulatory-report-lifecycle.test.ts`
- `core-back/test/reportEngineSdk/MerchantReportLine.test.ts`
- `core-back/test/security-regressions/c2-mfa.test.ts`
- `core-back/test/security-regressions/h3-admin-users-and-approvals.test.ts`
- `core-back/test/security-regressions/m9-m12-upload-kyb.test.ts`
- `deploy/backup-daemon/test/server.test.ts`
- `fake-rails-back/test/chaos.test.ts`
- `merchant-back/api/external/index.ts`
- `merchant-back/api/protected/cashouts.ts`
- `merchant-back/api/protected/webhooks.ts`
- `merchant-back/api/public/auth.ts`
- `merchant-back/lib/coreInternalClient.ts`
- `merchant-back/lib/security/index.ts`
- `merchant-back/lib/zReady/index.ts`
- `merchant-front/src/api/sandbox.ts`
- `merchant-front/src/pages/sandbox/overview/index.tsx`
- `tests/e2e/admin/table-and-padding-geometry.spec.ts`

## Key Files

| File | Symbols |
|------|---------|
| `admin-back/api/forward.ts` | options, ForwardOptions |
| `admin-back/api/protected/academy.ts` | _request, response, next, noStore |
| `admin-back/api/public/auth.ts` | limited, _req, res |
| `admin-back/lib/coreInternalClient.ts` | isApiErrorLike, error, code, mapCoreTransportError, error |
| `admin-back/lib/error/index.ts` | details, __symbol, reference, code, statusCode, ... |
| `admin-back/lib/requestLogger/index.ts` | Request |
| `admin-back/lib/security/index.ts` | _req, next, securityHeaders, res |
| `admin-back/lib/zReady/index.ts` | allowedMimes, assertAllowedUpload, normalized, detected, maxBytes, ... |
| `admin-back/test/admin-surface.test.ts` | proxyRequest, remoteAddress, headers |
| `admin-front/public/report-engine/paged-preview-bridge.js` | count, send |
| `admin-front/src/components/academy/useAcademyProgress.ts` | lessonId, setActiveTrack, track, version, completeLesson, ... |
| `admin-front/src/pages/join-requests/new.tsx` | create, body, clean, error, payload, ... |
| `checkout-back/api/public/inbound.ts` | limited, res, _req |
| `checkout-back/lib/coreInternalClient.ts` | mapCoreTransportError, error, code, error, isApiErrorLike |
| `checkout-back/lib/security/index.ts` | _req, res, next, securityHeaders |
| `core-back/api/internal/academy.ts` | version, user, result, route handler, prismaAcademyStore.save, ... |
| `core-back/api/internal/admin.ts` | input, knownType, periodStart, route handler, route handler, ... |
| `core-back/api/internal/adminCommerce.ts` | tx, route handler, token, value, merchant, ... |
| `core-back/api/internal/adminLedger.ts` | now, volumeRows, value, sinceWindow, id, ... |
| `core-back/api/internal/adminOperations.ts` | column, successRateOf, supportsStatusCheck, application, successes, ... |
| `core-back/api/internal/adminReportEngine.ts` | zipBuffer, chromeOverrideDependency, type, route handler, now, ... |
| `core-back/api/internal/adminSliceHelpers.ts` | requestId, actor, actor, request, auditBase, ... |
| `core-back/api/internal/adminSystem.ts` | templateItem, route handler, template, route handler, jobItem, ... |
| `core-back/api/internal/backups.ts` | daemonOverview, checkerRole, approval, input, claimed, ... |
| `core-back/api/internal/checkout.ts` | unavailable, resolver, db, parsed, cancelAttemptAtomically, ... |
| `core-back/api/internal/json.ts` | value, json, jsonOptional, value |
| `core-back/api/internal/ledgerLines.ts` | where, found, lines, side, values, ... |
| `core-back/api/internal/merchant.ts` | merchantVisibleDecisionReasonCode, route handler, createLink, where, route handler, ... |
| `core-back/api/internal/merchantReportEngine.ts` | result, buffer, storedMerchantFiles, tierDiagnostics, route handler, ... |
| `core-back/api/internal/objectStorage.ts` | asApiError, request, principal, handler, fn, ... |
| `core-back/api/internal/reconciliationUpload.ts` | readMetadata, ReconciliationUploadResult, createReconciliationUploadHandler, parsed, request, ... |
| `core-back/api/internal/reportPreviewPolicy.ts` | requiredAuthorities, actor, inference, PreviewAccessDecision, previewAccessDecision, ... |
| `core-back/api/internal/sandboxControl.ts` | route handler, balance, requireMerchantForAccounts, route handler, walletBalances, ... |
| `core-back/api/middleware/authDoubleCheck.ts` | principal, clientIp, bearerToken, _response, request, ... |
| `core-back/api/middleware/makerCheckerGuard.ts` | makerUserId, applyJsonPatch, segment, assertCheckerIsNotMaker, ApprovalActor, ... |
| `core-back/engine/academy/certificate.ts` | input, revokeAcademyCertificate, certificate |
| `core-back/engine/apiConsumer/ConsumerRegistry.ts` | invalidateCredential, credentialSetId, key, consumer, promise |
| `core-back/engine/compliance/OperatorCaseSink.ts` | open, created, notes, existing, input, ... |
| `core-back/engine/compliance/incidents.ts` | incidentTimestampField, status, incidentPostmortemDueAt, resolvedAt, severity, ... |
| `core-back/engine/compliance/reporting/ReportGenerationService.ts` | value, input, contentCiphertext, payload, current, ... |
| `core-back/engine/compliance/reporting/baselineSchemas.ts` | ensureBaselineReportingSchemas, db, sha256, schema, definitionSha256, ... |
| `core-back/engine/compliance/tippingOff.ts` | match, variables, channel, assertTemplateAllowedForChannel, template, ... |
| `core-back/engine/crypto/Vault.ts` | authTag, ciphertext, cipher, keyId, plaintext, ... |
| `core-back/engine/db/repositories.ts` | tx, findTemplate, merchantId, created, listReportingRules, ... |
| `core-back/engine/flow/NativeAdapterRegistry.ts` | has, code |
| `core-back/engine/flow/VisibleRailsCatalog.ts` | value, asStringArray |
| `core-back/engine/flow/VisibleRailsResolver.ts` | expiresAt, now, effectiveRouteHealth, route |
| `core-back/engine/governance/GovernanceExecution.ts` | executeApprovalSubject, joinRequests, role, merchant, input, ... |
| `core-back/engine/guards/AttemptGuardPipeline.ts` | request, selected, rail, route, routes, ... |
| `core-back/engine/ledger/InvariantVerifier.ts` | accounts, InvariantResult, line, verify, balance, ... |
| `core-back/engine/ledger/commissionNetting.ts` | wallet, merchantId, currency, prismaCommissionNettingStore.entryExists, entry, ... |
| `core-back/engine/ledger/ledgerAlerts.ts` | input, created, db, error, raiseLedgerCase, ... |
| `core-back/engine/notifications/CommunicationTransport.ts` | RuntimeTransportDatabase |
| `core-back/engine/rails/FakeRailsControlClient.ts` | FakeRailsAccount, merchantId, accountId, filters, assertMerchantAccount, ... |
| `core-back/engine/reportStudio/assetStorage.ts` | sdk, getAssetBuffer, params, constructor, buffer |
| `core-back/engine/reportStudio/merchantHostConfig.ts` | getMerchantReportHostConfig |
| `core-back/engine/reportStudio/merchantReportEngine.ts` | assertMerchantQuota, status, isNewCode, now, entry, ... |
| `core-back/engine/reportStudio/reconcileChromeDefaults.ts` | reconcileReportChromeDefaults, RevokedChromeDefault, revoked |
| `core-back/engine/routeHealth/RouteHealthProbeService.ts` | result, httpStatus, credentialSetId, route, started, ... |
| `core-back/engine/routeHealth/override.ts` | clearRouteHealthOverride, maxDays, row, state, RouteHealthOverrideResult, ... |
| `core-back/engine/routeHealth/policy.ts` | fallback, row, fallback, model, readRouteHealthPolicy, ... |
| `core-back/engine/runtime/callbackVerifier.ts` | reason, value, callbackVerificationError, sha256Hex |
| `core-back/engine/runtime/contextCipher.ts` | value, plaintext, encrypt, decrypt, payload |
| `core-back/engine/runtime/index.ts` | getPlatformRuntime, db |
| `core-back/engine/runtime/platform.ts` | value, attempt, plaintext, entries, credentialSet, ... |
| `core-back/engine/runtime/slotStore.ts` | amount, operatorCase, attempt, meta, linkId, ... |
| `core-back/engine/workers/BackgroundJobHandlers.ts` | engine.refund, adjustmentId, attempt, amount |
| `core-back/engine/workers/KybExpiryWorker.ts` | startPeriodicRevalidations, policy, overdue, now, now, ... |
| `core-back/engine/workers/OutboxNotificationWorker.ts` | phone, fanOutSms, smsTemplate, config, notification, ... |
| `core-back/engine/workers/PlatformMonitorWorker.ts` | meta, line, isUniqueViolation, raise, appendNote, ... |
| `core-back/engine/workers/communicationMonitorChecks.ts` | status, db, failures, day, lastTest, ... |
| `core-back/engine/workers/productionRuntime.ts` | handler.findChannelPathToken, extraChecks.fetchOverview, channelId, plaintext, channel, ... |
| `core-back/generated/prisma/internal/prismaNamespace.ts` | TransactionClient, DefaultPrismaClient |
| `core-back/lib/approvalQueue.ts` | expiresAt, approvalSubjectTypeVariants, types, approvalIsExpired, type, ... |
| `core-back/lib/audit/writeAudit.ts` | writeAuditLog |
| `core-back/lib/auth/emailVerification.ts` | identifier, userId, userFilterFor, AuthUserRecord, email, ... |
| `core-back/lib/auth/googleOAuth.ts` | emailIdentity, input, value, value, claims, ... |
| `core-back/lib/auth/index.ts` | plaintext, userId, verifyPasswordOrDummy, verifyPassword, hashMfaCode, ... |
| `core-back/lib/auth/merchantAuthorities.ts` | held, effectiveMerchantAuthorities, assertGrantableMerchantRole, held, assertGrantableMerchantAuthorities, ... |
| `core-back/lib/auth/mfaChallenges.ts` | Row, deliveries, db, sealMfaAddress, input, ... |
| `core-back/lib/auth/passwordReset.ts` | challenge, now, user, db, input, ... |
| `core-back/lib/auth/revocation.ts` | jti, nowMs, revokeSession, ttlMs, store, ... |
| `core-back/lib/auth/sharedState.ts` | del, AuthStateStore, local, keys, getAuthStateStore, ... |
| `core-back/lib/auth/throttle.ts` | clearFailures, ThrottlePolicy, identifier, assertNotThrottled, ip, ... |
| `core-back/lib/auth/uiAuthorities.ts` | authorities, buildAdminUserInfo, authority, uiAuthority, buildUiAuthoritiesMap, ... |
| `core-back/lib/commerceStatus.ts` | status, _env, assertCommerceActive, status, status, ... |
| `core-back/lib/commissionNotifications.ts` | ensureCommissionNotificationTemplates, email, channel, input, merchant, ... |
| `core-back/lib/communication/notices.ts` | rows, securityNoticeChannels, channel, delivery, templateCode, ... |
| `core-back/lib/communication/policy.ts` | recipient, shouldSendSms, config, config, email, ... |
| `core-back/lib/communication/settings.ts` | phone, row, value, email, rows, ... |
| `core-back/lib/communication/settingsWrite.ts` | previousVersion, tx, previous, version, input, ... |
| `core-back/lib/communication/templates.ts` | db, ensureCommunicationTemplates, delegate |
| `core-back/lib/communication/testDelivery.ts` | TestDeliveryDatabase |
| `core-back/lib/contentDisposition.ts` | asciiName, fileName, base, fallbackName, contentDisposition, ... |
| `core-back/lib/error/index.ts` | parseOrThrow, T, details, result, data, ... |
| `core-back/lib/executionPlane.ts` | plane, parsePlane, getExecutionPlane, plane, isLivePlane, ... |
| `core-back/lib/globalSearch.ts` | row, kybDocumentProvider.extractMatchSignals |
| `core-back/lib/joinRequestOnboarding.ts` | payoutAccountHash, nationalIdHash, sha256Hex, normalized, value, ... |
| `core-back/lib/kybNotifications.ts` | db, maskAddress, merchant, ensureKybNotificationTemplates, queueKybNotification, ... |
| `core-back/lib/kybReview.ts` | oneDay, distinctDuplicateMerchantIds, from, daysUntilExpiry, tier, ... |
| `core-back/lib/kybScan.ts` | KybScanStatus, scanKybBytes, bytes, mode |
| `core-back/lib/listQuery.ts` | orderBy, value, raw, path, entries, ... |
| `core-back/lib/merchantOps.ts` | parsed, channel, input, template, merchant, ... |
| `core-back/lib/objectStorageSdk/crypto.ts` | getActiveVersion |
| `core-back/lib/objectStorageSdk/index.ts` | input, batchSize, graceTime, tx, targetVersion, ... |
| `core-back/lib/objectStorageSdk/runtime.ts` | getObjectStorageSdk, prisma |
| `core-back/lib/objectStorageSdk/types.ts` | ReleaseLockInput |
| `core-back/lib/operatorCases.ts` | InquiryEligibilityInput, InquiryEligibility, status, input, operatorCaseInquiryEligibility, ... |
| `core-back/lib/operatorCases/caseCatalog.ts` | CaseDomain, actionsForCase, hasAttempt, subjectLabel, subjectKey, ... |
| `core-back/lib/operatorCases/caseService.ts` | now, model, metaForNewCase, open, input, ... |
| `core-back/lib/realtimeBus.ts` | listener, RealtimePosEvent, event, publishRealtimePos, subscribeRealtimePos, ... |
| `core-back/lib/reportEngineSdk/compatibility/chromeCompatibility.ts` | compatibility, input, ChromeCompatibilityResult, base, issues, ... |
| `core-back/lib/reportEngineSdk/compatibility/reportCompatibility.ts` | parsed, declared, result, input, ClassifyStoredReportSpecInput, ... |
| `core-back/lib/reportEngineSdk/migrations/buildMigrationPrompt.ts` | input, MigrationPromptInput, compatibility, compatibility, buildChromeMigrationPrompt, ... |
| `core-back/lib/reportEngineSdk/migrations/reportMigrationRegistry.ts` | toMajor, toEngineVersion, ReportEngineMigrationGuide, MigrationSubject, findMigrationGuide, ... |
| `core-back/lib/reportEngineSdk/specHash.ts` | value, canonicalJson, spec, specContentSha256 |
| `core-back/lib/reportEngineSdk/version.ts` | version, major, major, majorVersionOf, version, ... |
| `core-back/lib/reportingCurrency.ts` | resolveReportingCurrency, requested, value |
| `core-back/lib/staffInvitation.ts` | Delegates, token, now, token, input, ... |
| `core-back/lib/storageEngine/backupControlClient.ts` | isBackupDaemonConfigured, getBackupControlClient, overview |
| `core-back/lib/storageEngine/index.ts` | engine, readThroughReplicaOrPrimary, T, primary, timeoutMs, ... |
| `core-back/lib/storageEngine/leaderElection.ts` | status |
| `core-back/lib/storageEngine/shardBalances.ts` | naturalShardBalance, AccountCheckpointSummary, accountType, value, shardTotal, ... |
| `core-back/lib/xlsx/template.ts` | sheets, files, issues, externalLinks, analyzeWorkbookTemplate, ... |
| `core-back/prisma/seed.ts` | content, template, channel, reportingRuleSeeds, user, ... |
| `core-back/prisma/seedBlueprints.ts` | versions, environment, version, prisma, existing, ... |
| `core-back/prisma/seedFakeRails.ts` | code, deriveFakeRailsSecret, ref, entries, purpose, ... |
| `core-back/prisma/seedGuides.ts` | code, client, client, seedCheckoutSupport, seedRailHelpGuides, ... |
| `core-back/scripts/backfillOperatorCases.ts` | row, notes, main, detail, reportTitle, ... |
| `core-back/scripts/create-admin.ts` | created, existing, main, parsed, updated, ... |
| `core-back/scripts/seedOperatorCaseShowcase.ts` | meta, ok, existing, routeId, reportLabel, ... |
| `core-back/test/admin-commerce.test.ts` | over, principal |
| `core-back/test/aml-resolution-finalization.test.ts` | args, findUnique |
| `core-back/test/automation/commission-netting.test.ts` | request, catalog, amount |
| `core-back/test/automation/deadline-worker.test.ts` | row, mk, catalog, slaHours, createdAt, ... |
| `core-back/test/automation/expiry-housekeeping.test.ts` | user, note, row, minutesOld, payload, ... |
| `core-back/test/automation/expiry-notice.test.ts` | token, row, catalog, input |
| `core-back/test/automation/join-request-expiry.test.ts` | ageDays, status, catalog, request, slaDueInDays |
| `core-back/test/automation/kyb-expiry-cursor.test.ts` | index, merchantId |
| `core-back/test/automation/kyb-scan.test.ts` | document, objectId, options, sha256, text, ... |
| `core-back/test/automation/regulatory-reports.test.ts` | row, rule, conditions, options |
| `core-back/test/backup-admin/backup-admin-routes.test.ts` | approval, createApproval, overrides, makerUserId |
| `core-back/test/compliance-input-validation.test.ts` | action, apiErrorOf, error |
| `core-back/test/content-disposition.test.ts` | route handler |
| `core-back/test/e2e/postgres-payment.test.ts` | installFetchRedirect, passthrough, port |
| `core-back/test/edge-cases/catalog-140.test.ts` | server, port, payload, body, app, ... |
| `core-back/test/edge-cases/helpers.ts` | findMany, where, findFirst, matches, row, ... |
| `core-back/test/exhaustive/02-ledger/property-fuzzer-10k.test.ts` | amount, direction, signed, accountType, current, ... |
| `core-back/test/exhaustive/05-api-matrix/list-query-filters-all-27-endpoints.test.ts` | specFor, QueryCase, name |
| `core-back/test/exhaustive/05-api-matrix/mtls-channel-isolation.test.ts` | request, error, run, fakeRequest, socket, ... |
| `core-back/test/exhaustive/_harness.ts` | candidate, errorStatus, error |
| `core-back/test/gaps/gap-015-018-regressions.test.ts` | ctx, run, client |
| `core-back/test/gateway-rollback-go-live.test.ts` | rollback, versionId, fixture |
| `core-back/test/helpers/backgroundJobFake.ts` | row, updateMany, args, count |
| `core-back/test/ledger-checkpoint-worker.test.ts` | account, checkpointOf, row, shardId |
| `core-back/test/regulatory-report-lifecycle.test.ts` | createReport, fixture, actorUserId, reportId, fixture, ... |
| `core-back/test/reportEngineSdk/MerchantReportLine.test.ts` | getMerchantReportGatewayReportHost |
| `core-back/test/security-regressions/c2-mfa.test.ts` | issue, store, over |
| `core-back/test/security-regressions/h3-admin-users-and-approvals.test.ts` | checkerUserId, exec, payload |
| `core-back/test/security-regressions/m9-m12-upload-kyb.test.ts` | handler, runs, audits, call, existingRun, ... |
| `deploy/backup-daemon/test/server.test.ts` | body, path, walRequest, method |
| `fake-rails-back/test/chaos.test.ts` | body, request |
| `merchant-back/api/external/index.ts` | _req, limited, res |
| `merchant-back/api/protected/cashouts.ts` | route handler, _res, header, idempotencyKeyFromHeader, body, ... |
| `merchant-back/api/protected/webhooks.ts` | noStore, response, route handler, route handler, _request, ... |
| `merchant-back/api/public/auth.ts` | requireAuthHeader, next, _res, _req, res, ... |
| `merchant-back/lib/coreInternalClient.ts` | code, isApiErrorLike, error, mapCoreTransportError, error |
| `merchant-back/lib/security/index.ts` | securityHeaders, _req, res, next |
| `merchant-back/lib/zReady/index.ts` | declaredMime, matches, normalized, candidate, assertAllowedUpload, ... |
| `merchant-front/src/api/sandbox.ts` | SandboxStudioOverview |
| `merchant-front/src/pages/sandbox/overview/index.tsx` | Audit, RecentPayment |
| `tests/e2e/admin/table-and-padding-geometry.spec.ts` | label, count, count, index, expectDisciplinedActions, ... |

## Connected Communities

- **test +225 dirs** (314 cross-edges)
- **test +36 dirs** (83 cross-edges)
- **builders/model +87 dirs** (67 cross-edges)
- **test +67 dirs** (60 cross-edges)
- **e2e/admin +191 dirs** (48 cross-edges)
- **engine/ledger +13 dirs** (46 cross-edges)
- **api/protected +17 dirs** (35 cross-edges)
- **components/search +30 dirs** (22 cross-edges)
- **engine/db +3 dirs · model** (21 cross-edges)
- **tools/parity +25 dirs** (19 cross-edges)
- **test/automation +27 dirs** (14 cross-edges)
- **test +39 dirs** (14 cross-edges)
- **engine/reportStudio +2 dirs** (13 cross-edges)
- **backup-daemon/src +33 dirs** (13 cross-edges)
- **components/guide +52 dirs** (12 cross-edges)
- **api/internal +1 dirs · request** (11 cross-edges)
- **storageEngine +10 dirs** (9 cross-edges)
- **api/internal +1 dirs · queryString** (8 cross-edges)
- **platform/components +26 dirs** (8 cross-edges)
- **engine/runtime +3 dirs** (8 cross-edges)
- **reportEngineSdk/verifier +6 dirs** (8 cross-edges)
- **engine/webhooks +2 dirs** (8 cross-edges)
- **core-back/lib +15 dirs** (7 cross-edges)
- **builders/model +20 dirs** (6 cross-edges)
- **api/internal +1 dirs · detectDuplicateFlags** (6 cross-edges)
- **engine/workers +15 dirs** (5 cross-edges)
- **components/academy · flushAcademyProgress** (4 cross-edges)
- **api/internal · loadApplicationTokenStats** (4 cross-edges)
- **engine/reportStudio +3 dirs** (4 cross-edges)
- **core-back/lib +1 dirs · hasConfidentialAmlAccess** (3 cross-edges)
- **api/internal +1 dirs · invalidateGateway** (3 cross-edges)
- **api/internal +1 dirs · redactedBodyPreview** (3 cross-edges)
- **compliance/reporting +6 dirs** (3 cross-edges)
- **objectStorageSdk +5 dirs** (3 cross-edges)
- **pages/kyb +49 dirs** (3 cross-edges)
- **engine/academy +1 dirs · audit** (3 cross-edges)
- **test · createAutomationCatalog** (3 cross-edges)
- **prisma · seedFakeRails** (2 cross-edges)
- **test · fakeTable** (2 cross-edges)
- **engine · purgeAttempts** (2 cross-edges)
- **reportEngineSdk/compatibility · asRecord · reportCompatibility** (2 cross-edges)
- **engine/db +5 dirs · run** (2 cross-edges)
- **. +10 dirs** (2 cross-edges)
- **communication +1 dirs · sendTestEmail** (2 cross-edges)
- **filing +1 dirs · dispatchFiling** (2 cross-edges)
- **engine/governance · topLevelFieldOfPointer** (2 cross-edges)
- **test/helpers +4 dirs** (2 cross-edges)
- **backup-daemon/test +2 dirs · localDrills** (2 cross-edges)
- **reportEngineSdk/compatibility · asRecord · chromeCompatibility** (2 cross-edges)
- **communication +1 dirs · mergedEmail** (2 cross-edges)
- **api/internal · auditStoreParamsFromRequest** (2 cross-edges)
- **test +14 dirs** (2 cross-edges)
- **storageEngine +1 dirs · call** (2 cross-edges)
- **core-back/lib · isAttemptCounted** (2 cross-edges)
- **invalidationBus · publish** (2 cross-edges)
- **xlsx +1 dirs** (2 cross-edges)
- **engine/db +3 dirs · postSettlementSweeps** (2 cross-edges)
- **test +4 dirs · create** (2 cross-edges)
- **core-back/lib · encodeListCursor** (1 cross-edges)
- **api/internal +2 dirs** (1 cross-edges)
- **engine/specImporter · materializeSpec** (1 cross-edges)
- **engine/db +3 dirs · handleAttempt** (1 cross-edges)
- **. +2 dirs · repeatTableHeaders** (1 cross-edges)
- **engine/reportStudio +1 dirs · merchantCacheKey** (1 cross-edges)
- **engine/flow · dailyProcessedAmountByRoute** (1 cross-edges)
- **engine/workers · inboundRouteFailureOutcome** (1 cross-edges)
- **compliance/reporting +1 dirs · buildCanonicalReportContext** (1 cross-edges)
- **engine/specImporter · buildTranscriptKit** (1 cross-edges)
- **engine/crypto · visit** (1 cross-edges)
- **scripts · buildAdminUserData** (1 cross-edges)
- **core-back/lib +1 dirs · idSearchFilter** (1 cross-edges)
- **storageEngine +3 dirs** (1 cross-edges)
- **test/engine +11 dirs** (1 cross-edges)
- **. +5 dirs** (1 cross-edges)
- **test +4 dirs · text** (1 cross-edges)
- **engine/workers +2 dirs · tick** (1 cross-edges)
- **components/JsonPatchDiff +3 dirs** (1 cross-edges)
- **engine/flow +3 dirs** (1 cross-edges)
- **engine/flow · startOfDayInTimeZone** (1 cross-edges)
- **prisma · seedSystemGlAccounts** (1 cross-edges)
- **core-back/lib · containsActiveContent** (1 cross-edges)
- **engine/routeHealth** (1 cross-edges)
- **engine/workers · tick · PlatformMonitorWorker** (1 cross-edges)
- **core-back/lib · assertApplicationActive** (1 cross-edges)
- **engine/workers +3 dirs · verifySessionSafety** (1 cross-edges)
- **api/internal +1 dirs · claimAttemptForConfirm** (1 cross-edges)
- **components/academy +2 dirs · normalise** (1 cross-edges)
- **backup-daemon/test +9 dirs** (1 cross-edges)
- **reportEngineSdk/verifier +5 dirs** (1 cross-edges)
- **storageEngine · executeOnce** (1 cross-edges)
- **api/internal · readFourEyesSetting** (1 cross-edges)
- **engine/workers · listUpdateSweep** (1 cross-edges)
- **test/engine +8 dirs** (1 cross-edges)
- **. +9 dirs** (1 cross-edges)
- **engine/db +2 dirs · getPlatformSetting** (1 cross-edges)
- **prisma/models +26 dirs** (1 cross-edges)
- **compliance/reporting +1 dirs · validateNode** (1 cross-edges)
- **test · find** (1 cross-edges)
- **tools/parity +11 dirs** (1 cross-edges)
- **engine/workers · clear** (1 cross-edges)
- **test +1 dirs · get** (1 cross-edges)
- **engine/runtime · runProbeCheck** (1 cross-edges)
- **. +3 dirs · detectUploadMime** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-2118")
explore(operation:"context", task:"understand api/internal +70 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
