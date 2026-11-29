---
name: gortex-prisma-models-26-dirs
description: "Work in the prisma/models +26 dirs area — 6535 symbols across 158 files (94% cohesion)"
---

# prisma/models +26 dirs

6535 symbols | 158 files | 94% cohesion

## When to Use

Use this skill when working on files in:
- `admin-front/src/components/builders/model/amlRules.ts`
- `admin-front/src/components/ledger/journalModel.ts`
- `admin-front/src/pages/join-requests/joinRequestHelp.ts`
- `admin-front/src/pages/join-requests/types.ts`
- `admin-front/src/pages/kyb/types.ts`
- `admin-front/src/pages/merchants/index.tsx`
- `admin-front/src/pages/merchants/types.ts`
- `admin-front/src/pages/operator-cases/types.ts`
- `admin-front/src/pages/routes/components/RouteHealthDrawer.tsx`
- `backend-rs/tools/parity/parity-md.ts`
- `checkout-front/src/components/renderers/types.ts`
- `core-back/engine/apiConsumer/ApiConsumer.ts`
- `core-back/engine/compliance/ReportingRuleEvaluator.ts`
- `core-back/engine/compliance/incidents.ts`
- `core-back/engine/compliance/reporting/types.ts`
- `core-back/engine/db/ports.ts`
- `core-back/engine/flow/DynamicRailEngine.ts`
- `core-back/engine/flow/StepExecutor.ts`
- `core-back/engine/flow/VisibleRailsResolver.ts`
- `core-back/engine/governance/ApprovalService.ts`
- `core-back/engine/governance/DetailChangeService.ts`
- `core-back/engine/reconciliation/StatementIngestor.ts`
- `core-back/engine/routeHealth/RouteHealthProbeService.ts`
- `core-back/engine/routeHealth/types.ts`
- `core-back/generated/prisma/commonInputTypes.ts`
- `core-back/generated/prisma/enums.ts`
- `core-back/generated/prisma/internal/prismaNamespace.ts`
- `core-back/generated/prisma/models/AcademyCertificate.ts`
- `core-back/generated/prisma/models/AccessToken.ts`
- `core-back/generated/prisma/models/AccessTokenIp.ts`
- `core-back/generated/prisma/models/Adjustment.ts`
- `core-back/generated/prisma/models/AmlCase.ts`
- `core-back/generated/prisma/models/AmlCaseEvidence.ts`
- `core-back/generated/prisma/models/AmlRule.ts`
- `core-back/generated/prisma/models/AmlScreening.ts`
- `core-back/generated/prisma/models/AmlScreeningMatch.ts`
- `core-back/generated/prisma/models/Application.ts`
- `core-back/generated/prisma/models/ApprovalRequest.ts`
- `core-back/generated/prisma/models/Asset.ts`
- `core-back/generated/prisma/models/AttemptGroup.ts`
- `core-back/generated/prisma/models/AttemptStepLog.ts`
- `core-back/generated/prisma/models/AuditChainAnchor.ts`
- `core-back/generated/prisma/models/AuditLog.ts`
- `core-back/generated/prisma/models/AuditOutbox.ts`
- `core-back/generated/prisma/models/BackgroundJob.ts`
- `core-back/generated/prisma/models/BackupCatalogRun.ts`
- `core-back/generated/prisma/models/BackupRestoreDrill.ts`
- `core-back/generated/prisma/models/BeneficialOwner.ts`
- `core-back/generated/prisma/models/CashoutRequest.ts`
- `core-back/generated/prisma/models/CommissionProfile.ts`
- `core-back/generated/prisma/models/CommunicationChannelStatus.ts`
- `core-back/generated/prisma/models/ConfirmationChannel.ts`
- `core-back/generated/prisma/models/CredentialSet.ts`
- `core-back/generated/prisma/models/CryptoProfile.ts`
- `core-back/generated/prisma/models/DeadlineStage.ts`
- `core-back/generated/prisma/models/DetailChangeLog.ts`
- `core-back/generated/prisma/models/Dispute.ts`
- `core-back/generated/prisma/models/DisputeAttachment.ts`
- `core-back/generated/prisma/models/ErrorMap.ts`
- `core-back/generated/prisma/models/ExternalFilingAdapter.ts`
- `core-back/generated/prisma/models/ExternalSubmission.ts`
- `core-back/generated/prisma/models/Flow.ts`
- `core-back/generated/prisma/models/FlowStep.ts`
- `core-back/generated/prisma/models/Gateway.ts`
- `core-back/generated/prisma/models/GatewayAuth.ts`
- `core-back/generated/prisma/models/GatewayEnvironment.ts`
- `core-back/generated/prisma/models/GatewayHealthSample.ts`
- `core-back/generated/prisma/models/GatewayInquirySchedule.ts`
- `core-back/generated/prisma/models/GatewaySetting.ts`
- `core-back/generated/prisma/models/GatewayVersion.ts`
- `core-back/generated/prisma/models/GatewayVersionEvidence.ts`
- `core-back/generated/prisma/models/GlAccount.ts`
- `core-back/generated/prisma/models/GlAccountShard.ts`
- `core-back/generated/prisma/models/GlShardCheckpoint.ts`
- `core-back/generated/prisma/models/GlShardRepair.ts`
- `core-back/generated/prisma/models/InboundEvent.ts`
- `core-back/generated/prisma/models/Incident.ts`
- `core-back/generated/prisma/models/IncidentActionItem.ts`
- `core-back/generated/prisma/models/IncidentCommunication.ts`
- `core-back/generated/prisma/models/IncidentLink.ts`
- `core-back/generated/prisma/models/IncidentResponder.ts`
- `core-back/generated/prisma/models/IncidentTimelineEntry.ts`
- `core-back/generated/prisma/models/JoinRequest.ts`
- `core-back/generated/prisma/models/JournalEntry.ts`
- `core-back/generated/prisma/models/JournalLine.ts`
- `core-back/generated/prisma/models/KybDocument.ts`
- `core-back/generated/prisma/models/KybRevalidationRequest.ts`
- `core-back/generated/prisma/models/ManualInstruction.ts`
- `core-back/generated/prisma/models/Merchant.ts`
- `core-back/generated/prisma/models/MerchantReportAssetBundle.ts`
- `core-back/generated/prisma/models/MerchantReportChromeSpecRecord.ts`
- `core-back/generated/prisma/models/MerchantReportExecutionAudit.ts`
- `core-back/generated/prisma/models/MerchantReportRateEvent.ts`
- `core-back/generated/prisma/models/MerchantReportSpecRecord.ts`
- `core-back/generated/prisma/models/MerchantReportStudioStatus.ts`
- `core-back/generated/prisma/models/MerchantWebhookDelivery.ts`
- `core-back/generated/prisma/models/MerchantWebhookEndpoint.ts`
- `core-back/generated/prisma/models/MfaChallenge.ts`
- `core-back/generated/prisma/models/Notification.ts`
- `core-back/generated/prisma/models/NotificationTemplate.ts`
- `core-back/generated/prisma/models/OAuthLoginTicket.ts`
- `core-back/generated/prisma/models/OAuthState.ts`
- `core-back/generated/prisma/models/OperatorCase.ts`
- `core-back/generated/prisma/models/OperatorCaseEvent.ts`
- `core-back/generated/prisma/models/OperatorCaseLink.ts`
- `core-back/generated/prisma/models/OutboxEvent.ts`
- `core-back/generated/prisma/models/PaymentAttempt.ts`
- `core-back/generated/prisma/models/PaymentLink.ts`
- `core-back/generated/prisma/models/PlatformSetting.ts`
- `core-back/generated/prisma/models/PlatformSettingSecret.ts`
- `core-back/generated/prisma/models/PollPolicy.ts`
- `core-back/generated/prisma/models/PosScreen.ts`
- `core-back/generated/prisma/models/PosTerminal.ts`
- `core-back/generated/prisma/models/Rail.ts`
- `core-back/generated/prisma/models/RailField.ts`
- `core-back/generated/prisma/models/RailRoute.ts`
- `core-back/generated/prisma/models/ReconciliationItem.ts`
- `core-back/generated/prisma/models/ReconciliationRun.ts`
- `core-back/generated/prisma/models/RedirectDefinition.ts`
- `core-back/generated/prisma/models/RegulatoryReport.ts`
- `core-back/generated/prisma/models/RegulatoryReportOutput.ts`
- `core-back/generated/prisma/models/RegulatoryReportSchema.ts`
- `core-back/generated/prisma/models/RegulatoryRuleSchemaBinding.ts`
- `core-back/generated/prisma/models/RegulatorySchemaDefaultBinding.ts`
- `core-back/generated/prisma/models/ReportAssetBundle.ts`
- `core-back/generated/prisma/models/ReportAssetBundleEntry.ts`
- `core-back/generated/prisma/models/ReportChromeSpecRecord.ts`
- `core-back/generated/prisma/models/ReportDefinitionSpecRecord.ts`
- `core-back/generated/prisma/models/ReportExecutionAuditRecord.ts`
- `core-back/generated/prisma/models/ReportingRule.ts`
- `core-back/generated/prisma/models/RmMerchantDailyStat.ts`
- `core-back/generated/prisma/models/RmRouteDailyVolume.ts`
- `core-back/generated/prisma/models/RouteHealthEvent.ts`
- `core-back/generated/prisma/models/RouteHealthProbe.ts`
- `core-back/generated/prisma/models/SandboxSyncAudit.ts`
- `core-back/generated/prisma/models/SessionRevocation.ts`
- `core-back/generated/prisma/models/StatementSource.ts`
- `core-back/generated/prisma/models/StatusRule.ts`
- `core-back/generated/prisma/models/StepOutput.ts`
- `core-back/generated/prisma/models/StepParameter.ts`
- `core-back/generated/prisma/models/StorageObject.ts`
- `core-back/generated/prisma/models/StorageObjectAccessLog.ts`
- `core-back/generated/prisma/models/StorageObjectLock.ts`
- `core-back/generated/prisma/models/SystemExecutionPlane.ts`
- `core-back/generated/prisma/models/User.ts`
- `core-back/generated/prisma/models/UserIdentity.ts`
- `core-back/generated/prisma/models/VelocityRule.ts`
- `core-back/generated/prisma/models/Wallet.ts`
- `core-back/generated/prisma/models/WidgetDefinition.ts`
- `core-back/generated/prisma/models/WorkerCursor.ts`
- `core-back/lib/communication/policy.ts`
- `core-back/lib/objectStorageSdk/blobStore.ts`
- `core-back/lib/objectStorageSdk/types.ts`
- `core-back/prisma/syntheticSeeder/generators/09_operatorCasesGenerator.ts`
- `core-back/test/automation/regulatory-reports.test.ts`
- `core-back/test/engine/visible-rails.test.ts`
- `core-back/test/reporting-rule-evaluator.test.ts`
- `merchant-front/src/components/guide/MerchantFeeCalculator.tsx`

## Key Files

| File | Symbols |
|------|---------|
| `admin-front/src/components/builders/model/amlRules.ts` | AmlRuleType |
| `admin-front/src/components/ledger/journalModel.ts` | JournalDirection |
| `admin-front/src/pages/join-requests/joinRequestHelp.ts` | isEditableStatus, status |
| `admin-front/src/pages/join-requests/types.ts` | JoinRequestStatus |
| `admin-front/src/pages/kyb/types.ts` | KybDocumentStatus |
| `admin-front/src/pages/merchants/index.tsx` | openInspection, onClick, row |
| `admin-front/src/pages/merchants/types.ts` | LatestJoinRequest, MerchantSummary, MerchantStatus, KybStatus |
| `admin-front/src/pages/operator-cases/types.ts` | GatewayInquiryScheduleStatus |
| `admin-front/src/pages/routes/components/RouteHealthDrawer.tsx` | HealthState |
| `backend-rs/tools/parity/parity-md.ts` | RouteStatus |
| `checkout-front/src/components/renderers/types.ts` | AttemptStatus |
| `core-back/engine/apiConsumer/ApiConsumer.ts` | AuthApply |
| `core-back/engine/compliance/ReportingRuleEvaluator.ts` | source, report, baselineReady, plaintext, RegulatoryReportStatus, ... |
| `core-back/engine/compliance/incidents.ts` | from, IncidentSeverity, IncidentStatus, to, canTransitionIncident |
| `core-back/engine/compliance/reporting/types.ts` | ReportOutputValidationStatus, ReportOutputFormat, RegulatorySchemaStatus, ReportSchemaRecord |
| `core-back/engine/db/ports.ts` | RiskTier, SettlementTarget, BackgroundJobType, BackgroundJobState |
| `core-back/engine/flow/DynamicRailEngine.ts` | FlowPhase |
| `core-back/engine/flow/StepExecutor.ts` | StepParameterSource, StepParameterPlace |
| `core-back/engine/flow/VisibleRailsResolver.ts` | CredentialPolicy, RoutingStrategy |
| `core-back/engine/governance/ApprovalService.ts` | ApprovalMode, ApprovalState |
| `core-back/engine/governance/DetailChangeService.ts` | DetailChangeSource |
| `core-back/engine/reconciliation/StatementIngestor.ts` | ReconciliationResult |
| `core-back/engine/routeHealth/RouteHealthProbeService.ts` | status, method, RouteHealthProbeResult |
| `core-back/engine/routeHealth/types.ts` | RouteHealthProbeMethod, RouteHealthProbeStatus |
| `core-back/generated/prisma/commonInputTypes.ts` | EnumStepParameterPlaceFilter, EnumReportOutputFormatNullableFilter, EnumAuthApplyFilter, EnumRoutingStrategyFilter, IntFilter, ... |
| `core-back/generated/prisma/enums.ts` | FlowPhase, RegulatorySchemaStatus, CredentialStatus, ApprovalState, NotificationChannel, ... |
| `core-back/generated/prisma/internal/prismaNamespace.ts` | XOR, InputJsonValue, Bytes, NoExpand, AtLeast, ... |
| `core-back/generated/prisma/models/AcademyCertificate.ts` | AcademyCertificateCreateManyRevokedByInput, AcademyCertificateUncheckedCreateNestedManyWithoutRevokedByInput, AcademyCertificateCreateOrConnectWithoutUserInput, AcademyCertificateUpdateWithoutRevokedByInput, AcademyCertificateUpdateArgs, ... |
| `core-back/generated/prisma/models/AccessToken.ts` | AccessTokenUncheckedUpdateManyWithoutApplicationInput, AccessTokenCreateOrConnectWithoutIpsInput, AccessTokenCreateNestedOneWithoutIpsInput, AccessTokenCreateWithoutMerchantInput, AccessTokenUncheckedUpdateManyWithoutMerchantNestedInput, ... |
| `core-back/generated/prisma/models/AccessTokenIp.ts` | AccessTokenIpUncheckedUpdateManyInput, AccessTokenIpUpdateManyArgs, AccessTokenIpUpdateManyMutationInput, AccessTokenIpUpdateManyAndReturnArgs, AccessTokenIpListRelationFilter, ... |
| `core-back/generated/prisma/models/Adjustment.ts` | AdjustmentUpdateOneWithoutDisputeNestedInput, AdjustmentUpsertWithWhereUniqueWithoutSourceAttemptInput, AdjustmentUpdateOneWithoutCashoutRequestsNestedInput, AdjustmentCreateNestedOneWithoutDisputeInput, AdjustmentUncheckedCreateNestedManyWithoutTargetGlAccountInput, ... |
| `core-back/generated/prisma/models/AmlCase.ts` | AmlCaseUncheckedCreateNestedManyWithoutAssignedReviewerInput, AmlCaseCountOutputTypeCountRegulatoryReportsArgs, AmlCaseCreateManyRuleInput, AmlCaseUncheckedUpdateManyWithoutRuleNestedInput, AmlCaseUpsertWithWhereUniqueWithoutAssignedReviewerInput, ... |
| `core-back/generated/prisma/models/AmlCaseEvidence.ts` | AmlCaseEvidenceUpdateManyMutationInput, AmlCaseEvidenceUpdateManyWithWhereWithoutAmlCaseInput, AmlCaseEvidenceListRelationFilter, AmlCaseEvidenceUncheckedUpdateManyWithoutStorageObjectInput, AmlCaseEvidenceCreateManyAmlCaseInput, ... |
| `core-back/generated/prisma/models/AmlRule.ts` | AmlRuleUpdateWithoutApprovalRequestInput, AmlRuleUncheckedUpdateManyInput, AmlRuleUncheckedCreateInput, AmlRuleUncheckedUpdateManyWithoutApprovalRequestInput, AmlRuleUncheckedCreateWithoutAmlCasesInput, ... |
| `core-back/generated/prisma/models/AmlScreening.ts` | AmlScreeningUpdateManyMutationInput, AmlScreeningUncheckedCreateWithoutAmlCasesInput, AmlScreeningCountOutputTypeCountMatchesArgs, AmlScreeningSelectUpdateManyAndReturn, EnumAmlScreeningTriggerFieldUpdateOperationsInput, ... |
| `core-back/generated/prisma/models/AmlScreeningMatch.ts` | AmlScreeningMatchCreateManyDispositionByInput, AmlScreeningMatchCreateInput, AmlScreeningMatchUpdateWithWhereUniqueWithoutDispositionByInput, AmlScreeningMatchUpdateWithWhereUniqueWithoutScreeningInput, AmlScreeningMatchUncheckedUpdateManyWithoutDispositionByInput, ... |
| `core-back/generated/prisma/models/Application.ts` | ApplicationUpdateManyWithWhereWithoutAssignedWalletInput, ApplicationUncheckedUpdateManyWithoutMerchantInput, ApplicationUncheckedCreateWithoutMerchantInput, ApplicationCreateNestedOneWithoutAccessTokensInput, ApplicationUpdateManyWithoutAssignedWalletNestedInput, ... |
| `core-back/generated/prisma/models/ApprovalRequest.ts` | ApprovalRequestWhereInput, ApprovalRequestScalarWhereInput, ApprovalRequestUncheckedUpdateWithoutAmlRulesInput, ApprovalRequestCreateOrConnectWithoutAuditLogsInput, ApprovalRequestCreateNestedOneWithoutGatewayVersionsInput, ... |
| `core-back/generated/prisma/models/Asset.ts` | AssetWhereUniqueInput, AssetUncheckedCreateWithoutRailsInput, AssetUncheckedUpdateManyInput, AssetUncheckedUpdateManyWithoutStorageObjectInput, AssetUpdateManyArgs, ... |
| `core-back/generated/prisma/models/AttemptGroup.ts` | AttemptGroupUpdateManyWithWhereWithoutLinkInput, AttemptGroupUncheckedUpdateManyWithoutLinkInput, AttemptGroupUpdateWithWhereUniqueWithoutLinkInput, AttemptGroupUpdateArgs, AttemptGroupCreateArgs, ... |
| `core-back/generated/prisma/models/AttemptStepLog.ts` | AttemptStepLogUncheckedCreateNestedManyWithoutStepInput, AttemptStepLogUpdateInput, AttemptStepLogUncheckedUpdateManyWithoutGatewayVersionInput, AttemptStepLogCreateNestedManyWithoutGatewayVersionInput, AttemptStepLogUncheckedUpdateManyWithoutAttemptInput, ... |
| `core-back/generated/prisma/models/AuditChainAnchor.ts` | AuditChainAnchorUncheckedUpdateInput, AuditChainAnchorUpdateManyAndReturnArgs, AuditChainAnchorUncheckedUpdateManyInput, AuditChainAnchorWhereInput, AuditChainAnchorUpdateManyMutationInput, ... |
| `core-back/generated/prisma/models/AuditLog.ts` | AuditLogUpdateWithWhereUniqueWithoutApprovalRequestInput, AuditLogUncheckedUpdateManyWithoutApprovalRequestNestedInput, AuditLogUpdateWithoutActorInput, AuditLogUncheckedCreateNestedManyWithoutApprovalRequestInput, AuditLogUncheckedCreateNestedManyWithoutActorInput, ... |
| `core-back/generated/prisma/models/AuditOutbox.ts` | AuditOutboxUncheckedCreateInput, AuditOutboxSelectUpdateManyAndReturn, AuditOutboxUncheckedUpdateManyInput, AuditOutboxUpdateManyMutationInput, AuditOutboxCreateInput, ... |
| `core-back/generated/prisma/models/BackgroundJob.ts` | EnumBackgroundJobStateFieldUpdateOperationsInput, BackgroundJobUpdateManyMutationInput, BackgroundJobFindUniqueOrThrowArgs, BackgroundJobCreateArgs, BackgroundJobUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/BackupCatalogRun.ts` | NullableBigIntFieldUpdateOperationsInput, BackupCatalogRunUpdateManyArgs, BackupCatalogRunUpdateManyAndReturnArgs, BackupCatalogRunWhereInput, BackupCatalogRunSelectUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/BackupRestoreDrill.ts` | BackupRestoreDrillWhereUniqueInput, BackupRestoreDrillCreateManyInput, BackupRestoreDrillUpdateArgs, BackupRestoreDrillUpdateManyAndReturnArgs, BackupRestoreDrillUncheckedCreateInput, ... |
| `core-back/generated/prisma/models/BeneficialOwner.ts` | BeneficialOwnerUncheckedCreateNestedManyWithoutMerchantInput, BeneficialOwnerUpdateManyMutationInput, BeneficialOwnerCreateManyMerchantInput, BeneficialOwnerCreateOrConnectWithoutMerchantInput, BeneficialOwnerUncheckedUpdateManyWithoutMerchantInput, ... |
| `core-back/generated/prisma/models/CashoutRequest.ts` | CashoutRequestUncheckedUpdateManyWithoutAdjustmentInput, CashoutRequestUncheckedCreateNestedManyWithoutMerchantInput, CashoutRequestUpdateManyWithWhereWithoutAdjustmentInput, CashoutRequestUncheckedCreateNestedManyWithoutAdjustmentInput, CashoutRequestUncheckedUpdateInput, ... |
| `core-back/generated/prisma/models/CommissionProfile.ts` | CommissionProfileUncheckedUpdateWithoutApplicationInput, CommissionProfileCreateWithoutApplicationInput, CommissionProfileUpdateToOneWithWhereWithoutPaymentAttemptsInput, CommissionProfileUpdateManyAndReturnArgs, CommissionProfileUpsertWithWhereUniqueWithoutApplicationInput, ... |
| `core-back/generated/prisma/models/CommunicationChannelStatus.ts` | CommunicationChannelStatusUpdateInput, CommunicationChannelStatusUncheckedUpdateInput, CommunicationChannelStatusUpdateManyMutationInput, CommunicationChannelStatusSelectUpdateManyAndReturn, CommunicationChannelStatusUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/ConfirmationChannel.ts` | ConfirmationChannelUncheckedUpdateInput, ConfirmationChannelUpdateWithoutCryptoProfileInput, EnumConfirmationChannelTypeFieldUpdateOperationsInput, ConfirmationChannelUpdateManyWithoutGatewayVersionNestedInput, ConfirmationChannelCreateManyCryptoProfileInputEnvelope, ... |
| `core-back/generated/prisma/models/CredentialSet.ts` | CredentialSetUpdateManyWithWhereWithoutOwnerMerchantInput, CredentialSetCountOutputTypeCountPaymentAttemptsArgs, CredentialSetCreateManyOwnerMerchantInput, CredentialSetWhereUniqueInput, CredentialSetUncheckedUpdateWithoutOwnerMerchantInput, ... |
| `core-back/generated/prisma/models/CryptoProfile.ts` | CryptoProfileNullableScalarRelationFilter, CryptoProfileUpdateWithWhereUniqueWithoutGatewayVersionInput, CryptoProfileCreateWithoutGatewayVersionInput, CryptoProfileUncheckedCreateNestedManyWithoutGatewayVersionInput, CryptoProfileUpsertWithWhereUniqueWithoutGatewayVersionInput, ... |
| `core-back/generated/prisma/models/DeadlineStage.ts` | DeadlineStageUpdateInput, DeadlineStageUpdateManyMutationInput, DeadlineStageUncheckedUpdateManyInput, DeadlineStageUpdateManyAndReturnArgs, DeadlineStageUpdateManyArgs, ... |
| `core-back/generated/prisma/models/DetailChangeLog.ts` | DetailChangeLogUpdateManyAndReturnArgs, DetailChangeLogCreateNestedManyWithoutMerchantInput, DetailChangeLogCreateInput, DetailChangeLogUncheckedCreateInput, DetailChangeLogCreateWithoutMerchantInput, ... |
| `core-back/generated/prisma/models/Dispute.ts` | DisputeScalarRelationFilter, DisputeGatewayIdExternalDisputeRefCompoundUniqueInput, DisputeUpsertArgs, DisputeUncheckedUpdateManyWithoutRailNestedInput, DisputeUpsertWithWhereUniqueWithoutAttemptInput, ... |
| `core-back/generated/prisma/models/DisputeAttachment.ts` | DisputeAttachmentCreateManyMerchantInput, DisputeAttachmentWhereInput, DisputeAttachmentUpdateWithWhereUniqueWithoutDisputeInput, DisputeAttachmentUpdateManyAndReturnArgs, DisputeAttachmentCreateManyStorageObjectInputEnvelope, ... |
| `core-back/generated/prisma/models/ErrorMap.ts` | ErrorMapUncheckedUpdateInput, ErrorMapCreateManyGatewayVersionInput, ErrorMapUpdateManyMutationInput, ErrorMapUpdateWithWhereUniqueWithoutGatewayVersionInput, ErrorMapUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/ExternalFilingAdapter.ts` | ExternalFilingAdapterUpdateManyAndReturnArgs, ExternalFilingAdapterCreateWithoutSubmissionsInput, ExternalFilingAdapterUpdateArgs, ExternalFilingAdapterUpdateWithoutSubmissionsInput, ExternalFilingAdapterWhereUniqueInput, ... |
| `core-back/generated/prisma/models/ExternalSubmission.ts` | ExternalSubmissionUpdateManyWithoutReportNestedInput, ExternalSubmissionUncheckedUpdateManyWithoutAdapterInput, ExternalSubmissionUncheckedUpdateManyWithoutReportInput, ExternalSubmissionUncheckedUpdateWithoutReportInput, ExternalSubmissionCreateManyAdapterInputEnvelope, ... |
| `core-back/generated/prisma/models/Flow.ts` | FlowUncheckedUpdateManyWithoutRailNestedInput, FlowUpdateWithoutStepsInput, FlowUncheckedCreateInput, FlowUpdateToOneWithWhereWithoutStepsInput, FlowUpsertWithWhereUniqueWithoutRailInput, ... |
| `core-back/generated/prisma/models/FlowStep.ts` | FlowStepUpdateToOneWithWhereWithoutParametersInput, FlowStepUpdateToOneWithWhereWithoutAttemptStepLogsInput, FlowStepCreateWithoutOutputsInput, EnumRetryPolicyFieldUpdateOperationsInput, FlowStepCreateManyFlowInputEnvelope, ... |
| `core-back/generated/prisma/models/Gateway.ts` | GatewayCreateNestedOneWithoutActiveVersionInput, GatewayUpdateToOneWithWhereWithoutDisputesInput, GatewayCountOutputTypeCountDisputesArgs, GatewayCreateWithoutDisputesInput, GatewayUncheckedUpdateWithoutDisputesInput, ... |
| `core-back/generated/prisma/models/GatewayAuth.ts` | GatewayAuthUpdateManyMutationInput, GatewayAuthCreateInput, GatewayAuthUpdateManyWithoutGatewayVersionNestedInput, GatewayAuthUncheckedCreateNestedManyWithoutGatewayVersionInput, GatewayAuthUpdateManyWithWhereWithoutGatewayVersionInput, ... |
| `core-back/generated/prisma/models/GatewayEnvironment.ts` | GatewayEnvironmentListRelationFilter, GatewayEnvironmentUncheckedCreateNestedManyWithoutGatewayVersionInput, GatewayEnvironmentCreateWithoutGatewayVersionInput, GatewayEnvironmentCreateOrConnectWithoutGatewayVersionInput, GatewayEnvironmentUncheckedCreateWithoutGatewayVersionInput, ... |
| `core-back/generated/prisma/models/GatewayHealthSample.ts` | GatewayHealthSampleCreateManyRouteInputEnvelope, GatewayHealthSampleUpdateManyAndReturnArgs, GatewayHealthSampleWhereInput, GatewayHealthSampleUncheckedUpdateManyWithoutRouteInput, GatewayHealthSampleCreateWithoutRouteInput, ... |
| `core-back/generated/prisma/models/GatewayInquirySchedule.ts` | GatewayInquiryScheduleUpdateManyWithWhereWithoutAttemptInput, GatewayInquiryScheduleUpdateManyMutationInput, GatewayInquiryScheduleCreateWithoutScheduledByInput, GatewayInquiryScheduleUncheckedCreateWithoutScheduledByInput, GatewayInquiryScheduleCreateInput, ... |
| `core-back/generated/prisma/models/GatewaySetting.ts` | GatewaySettingUpdateWithoutGatewayVersionInput, GatewaySettingUpsertWithoutGatewayVersionInput, GatewaySettingNullableScalarRelationFilter, GatewaySettingUpdateArgs, GatewaySettingUncheckedUpdateOneWithoutGatewayVersionNestedInput, ... |
| `core-back/generated/prisma/models/GatewayVersion.ts` | GatewayVersionUpdateOneRequiredWithoutEnvironmentsNestedInput, GatewayVersionUncheckedUpdateWithoutGatewayInput, GatewayVersionCreateManyRollbackVersionInputEnvelope, GatewayVersionUncheckedUpdateWithoutConfirmationChannelsInput, GatewayVersionUpdateManyWithWhereWithoutCreatedByInput, ... |
| `core-back/generated/prisma/models/GatewayVersionEvidence.ts` | GatewayVersionEvidenceCreateOrConnectWithoutGatewayVersionInput, GatewayVersionEvidenceUpsertWithoutGatewayVersionInput, GatewayVersionEvidenceUncheckedCreateWithoutGatewayVersionInput, GatewayVersionEvidenceUpdateOneWithoutGatewayVersionNestedInput, GatewayVersionEvidenceUpdateWithoutGatewayVersionInput, ... |
| `core-back/generated/prisma/models/GlAccount.ts` | GlAccountCreateWithoutShardsInput, GlAccountUpdateManyArgs, GlAccountUpdateManyWithWhereWithoutCredentialSetInput, GlAccountUpsertWithWhereUniqueWithoutGatewayInput, GlAccountCreateNestedManyWithoutCredentialSetInput, ... |
| `core-back/generated/prisma/models/GlAccountShard.ts` | GlAccountShardUpdateArgs, GlAccountShardCreateOrConnectWithoutGlAccountInput, GlAccountShardUpdateManyWithoutGlAccountNestedInput, GlAccountShardCreateWithoutRepairsInput, GlAccountShardUncheckedCreateWithoutCheckpointInput, ... |
| `core-back/generated/prisma/models/GlShardCheckpoint.ts` | GlShardCheckpointGlAccountIdShardIdCompoundUniqueInput, GlShardCheckpointUpdateManyMutationInput, GlShardCheckpointUpsertWithoutShardInput, GlShardCheckpointUpdateManyArgs, GlShardCheckpointUncheckedUpdateWithoutShardInput, ... |
| `core-back/generated/prisma/models/GlShardRepair.ts` | GlShardRepairUncheckedUpdateManyInput, GlShardRepairUpdateManyMutationInput, GlShardRepairCreateNestedManyWithoutShardInput, GlShardRepairUncheckedUpdateManyWithoutShardInput, GlShardRepairUpdateInput, ... |
| `core-back/generated/prisma/models/InboundEvent.ts` | InboundEventCreateNestedManyWithoutAttemptInput, InboundEventCreateManyGatewayInput, InboundEventUncheckedUpdateManyInput, InboundEventCreateOrConnectWithoutGatewayInput, InboundEventUpsertWithWhereUniqueWithoutGatewayInput, ... |
| `core-back/generated/prisma/models/Incident.ts` | IncidentUncheckedCreateWithoutCommunicationsInput, IncidentUpdateaffectedServicesInput, IncidentUncheckedUpdateWithoutRespondersInput, IncidentMinAggregateOutputType, IncidentCreateManyArgs, ... |
| `core-back/generated/prisma/models/IncidentActionItem.ts` | IncidentActionItemListRelationFilter, IncidentActionItemUpdateManyWithoutIncidentNestedInput, IncidentActionItemCreateNestedManyWithoutIncidentInput, IncidentActionItemUpdateManyMutationInput, IncidentActionItemWhereInput, ... |
| `core-back/generated/prisma/models/IncidentCommunication.ts` | IncidentCommunicationWhereInput, IncidentCommunicationUncheckedUpdateManyWithoutIncidentInput, IncidentCommunicationCreateManyIncidentInput, IncidentCommunicationUpdateManyAndReturnArgs, IncidentCommunicationUpdateManyWithWhereWithoutIncidentInput, ... |
| `core-back/generated/prisma/models/IncidentLink.ts` | IncidentLinkUpdateManyMutationInput, IncidentLinkUpdateInput, IncidentLinkUpdateManyArgs, IncidentLinkCreateOrConnectWithoutIncidentInput, EnumIncidentLinkTypeFieldUpdateOperationsInput, ... |
| `core-back/generated/prisma/models/IncidentResponder.ts` | IncidentResponderUpdateWithWhereUniqueWithoutIncidentInput, IncidentResponderUncheckedUpdateInput, IncidentResponderUpdateInput, IncidentResponderWhereInput, IncidentResponderUpdateManyWithWhereWithoutIncidentInput, ... |
| `core-back/generated/prisma/models/IncidentTimelineEntry.ts` | EnumIncidentTimelineTypeFieldUpdateOperationsInput, IncidentTimelineEntryUpdateArgs, IncidentTimelineEntryUpdateManyArgs, IncidentTimelineEntryUpdateWithoutIncidentInput, IncidentTimelineEntryUpdateManyWithWhereWithoutIncidentInput, ... |
| `core-back/generated/prisma/models/JoinRequest.ts` | JoinRequestUncheckedUpdateManyWithoutSubmittedByNestedInput, JoinRequestUncheckedUpdateManyWithoutMerchantInput, JoinRequestUncheckedCreateWithoutApprovalRequestInput, JoinRequestUpdateToOneWithWhereWithoutKybDocumentsInput, JoinRequestWhereUniqueInput, ... |
| `core-back/generated/prisma/models/JournalEntry.ts` | JournalEntryUpdateOneRequiredWithoutJournalLinesNestedInput, JournalEntryUncheckedCreateWithoutAmlCasesInput, JournalEntryUpdateOneWithoutPaymentAttemptsNestedInput, JournalEntryCountOutputTypeCountJournalLinesArgs, JournalEntryUpdateWithoutJournalLinesInput, ... |
| `core-back/generated/prisma/models/JournalLine.ts` | JournalLineUpdateInput, JournalLineCreateManyEntryInputEnvelope, JournalLineUpdateWithWhereUniqueWithoutGlAccountInput, JournalLineUncheckedCreateNestedManyWithoutGlAccountInput, JournalLineListRelationFilter, ... |
| `core-back/generated/prisma/models/KybDocument.ts` | KybDocumentUpdateWithWhereUniqueWithoutStorageObjectInput, KybDocumentListRelationFilter, KybDocumentUpsertWithWhereUniqueWithoutJoinRequestInput, KybDocumentUncheckedUpdateWithoutReviewedByInput, KybDocumentUpdateManyWithWhereWithoutStorageObjectInput, ... |
| `core-back/generated/prisma/models/KybRevalidationRequest.ts` | KybRevalidationRequestUncheckedUpdateManyWithoutFulfilledDocumentInput, KybRevalidationRequestScalarWhereInput, KybRevalidationRequestUncheckedUpdateInput, KybRevalidationRequestUncheckedCreateNestedManyWithoutRequestedByInput, KybRevalidationRequestUncheckedCreateNestedManyWithoutJoinRequestInput, ... |
| `core-back/generated/prisma/models/ManualInstruction.ts` | ManualInstructionListRelationFilter, ManualInstructionUpdateManyAndReturnArgs, ManualInstructionUpdateWithWhereUniqueWithoutRailInput, ManualInstructionUpdateWithoutRailInput, ManualInstructionUpdateManyArgs, ... |
| `core-back/generated/prisma/models/Merchant.ts` | MerchantCreateNestedOneWithoutAccessTokensInput, MerchantCreateWithoutJoinRequestsInput, MerchantUpdateOneRequiredWithoutAccessTokensNestedInput, MerchantCreateWithoutUsersInput, MerchantCreateNestedOneWithoutWalletsInput, ... |
| `core-back/generated/prisma/models/MerchantReportAssetBundle.ts` | MerchantReportAssetBundleUncheckedUpdateInput, MerchantReportAssetBundleWhereUniqueInput, MerchantReportAssetBundleIdMerchantIdCompoundUniqueInput, MerchantReportAssetBundleCreateManyStorageObjectInputEnvelope, MerchantReportAssetBundleMerchantIdBundleSha256CompoundUniqueInput, ... |
| `core-back/generated/prisma/models/MerchantReportChromeSpecRecord.ts` | MerchantReportChromeSpecRecordUpdateWithoutAssetBundleInput, MerchantReportChromeSpecRecordUncheckedUpdateManyWithoutAssetBundleNestedInput, MerchantReportChromeSpecRecordUncheckedUpdateInput, MerchantReportChromeSpecRecordCreateWithoutAssetBundleInput, MerchantReportChromeSpecRecordMerchantIdCodeVersionCompoundUniqueInput, ... |
| `core-back/generated/prisma/models/MerchantReportExecutionAudit.ts` | MerchantReportExecutionAuditUpdateManyWithoutMerchantSpecNestedInput, MerchantReportExecutionAuditCreateOrConnectWithoutMerchantSpecInput, MerchantReportExecutionAuditScalarWhereInput, MerchantReportExecutionAuditUncheckedCreateNestedManyWithoutMerchantSpecInput, MerchantReportExecutionAuditUncheckedUpdateManyInput, ... |
| `core-back/generated/prisma/models/MerchantReportRateEvent.ts` | MerchantReportRateEventUpdateManyAndReturnArgs, MerchantReportRateEventUpdateManyArgs, MerchantReportRateEventUpdateManyMutationInput, MerchantReportRateEventUncheckedUpdateManyInput, MerchantReportRateEventSelectUpdateManyAndReturn |
| `core-back/generated/prisma/models/MerchantReportSpecRecord.ts` | MerchantReportSpecRecordCreateOrConnectWithoutAssetBundleInput, MerchantReportSpecRecordWhereUniqueInput, MerchantReportSpecRecordIdMerchantIdCompoundUniqueInput, MerchantReportSpecRecordWhereInput, MerchantReportSpecRecordUpdateWithoutExecutionsInput, ... |
| `core-back/generated/prisma/models/MerchantReportStudioStatus.ts` | MerchantReportStudioStatusWhereInput, MerchantReportStudioStatusUncheckedUpdateInput, MerchantReportStudioStatusUpdateManyMutationInput, MerchantReportStudioStatusUpdateManyAndReturnArgs, MerchantReportStudioStatusUncheckedUpdateManyInput, ... |
| `core-back/generated/prisma/models/MerchantWebhookDelivery.ts` | MerchantWebhookDeliveryUpdateManyArgs, NullableIntFieldUpdateOperationsInput, MerchantWebhookDeliveryUncheckedUpdateWithoutMerchantInput, MerchantWebhookDeliveryUncheckedUpdateInput, MerchantWebhookDeliveryUpdateWithoutEndpointInput, ... |
| `core-back/generated/prisma/models/MerchantWebhookEndpoint.ts` | MerchantWebhookEndpointUpdateManyWithoutApplicationNestedInput, MerchantWebhookEndpointUpdateWithoutDeliveriesInput, MerchantWebhookEndpointCreateNestedManyWithoutMerchantInput, MerchantWebhookEndpointCreateManyMerchantInputEnvelope, MerchantWebhookEndpointUncheckedCreateInput, ... |
| `core-back/generated/prisma/models/MfaChallenge.ts` | MfaChallengeUncheckedCreateNestedManyWithoutUserInput, MfaChallengeUncheckedUpdateManyInput, MfaChallengeUpdateManyMutationInput, MfaChallengeCreateManyUserInput, MfaChallengeUncheckedUpdateWithoutUserInput, ... |
| `core-back/generated/prisma/models/Notification.ts` | NotificationListRelationFilter, NotificationUpdateManyWithoutRecipientMerchantNestedInput, NotificationUpdateManyWithWhereWithoutRecipientMerchantInput, NotificationCreateManyRecipientMerchantInput, NotificationUncheckedUpdateManyWithoutRecipientUserNestedInput, ... |
| `core-back/generated/prisma/models/NotificationTemplate.ts` | NotificationTemplateUncheckedUpdateInput, EnumConfidentialityClassFieldUpdateOperationsInput, NotificationTemplateUncheckedUpdateManyInput, NotificationTemplateUpdateManyAndReturnArgs, NotificationTemplateWhereInput, ... |
| `core-back/generated/prisma/models/OAuthLoginTicket.ts` | OAuthLoginTicketCreateOrConnectWithoutUserInput, OAuthLoginTicketUpdateInput, OAuthLoginTicketUncheckedUpdateManyWithoutUserInput, OAuthLoginTicketUncheckedUpdateWithoutUserInput, OAuthLoginTicketWhereUniqueInput, ... |
| `core-back/generated/prisma/models/OAuthState.ts` | OAuthStateUncheckedUpdateInput, OAuthStateWhereInput, OAuthStateUpdateManyMutationInput, OAuthStateUpdateManyAndReturnArgs, OAuthStateUpdateManyArgs, ... |
| `core-back/generated/prisma/models/OperatorCase.ts` | OperatorCaseCreateWithoutInquirySchedulesInput, OperatorCaseUncheckedUpdateWithoutEventsInput, OperatorCaseUncheckedCreateWithoutResolvedByInput, OperatorCaseCountOutputTypeCountEventsArgs, OperatorCaseNullableScalarRelationFilter, ... |
| `core-back/generated/prisma/models/OperatorCaseEvent.ts` | OperatorCaseEventUncheckedCreateWithoutOperatorCaseInput, OperatorCaseEventCreateManyOperatorCaseInput, OperatorCaseEventUpdateManyWithWhereWithoutOperatorCaseInput, OperatorCaseEventUpdateManyArgs, OperatorCaseEventUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/OperatorCaseLink.ts` | OperatorCaseLinkUpdateManyWithWhereWithoutOperatorCaseInput, OperatorCaseLinkCreateManyOperatorCaseInputEnvelope, OperatorCaseLinkUpdateWithoutOperatorCaseInput, OperatorCaseLinkUncheckedUpdateInput, OperatorCaseLinkUncheckedCreateNestedManyWithoutOperatorCaseInput, ... |
| `core-back/generated/prisma/models/OutboxEvent.ts` | OutboxEventWhereInput, OutboxEventCreateArgs, OutboxEventUpdateInput, OutboxEventSelectUpdateManyAndReturn, OutboxEventUpsertArgs, ... |
| `core-back/generated/prisma/models/PaymentAttempt.ts` | PaymentAttemptUpsertWithoutReconciliationItemsInput, PaymentAttemptCreateNestedOneWithoutAdjustmentsInput, PaymentAttemptUncheckedCreateNestedManyWithoutGatewayVersionInput, PaymentAttemptUpsertWithWhereUniqueWithoutCommissionProfileInput, PaymentAttemptCreateManyRouteInput, ... |
| `core-back/generated/prisma/models/PaymentLink.ts` | PaymentLinkUpsertWithWhereUniqueWithoutWalletInput, PaymentLinkCreateManyInput, PaymentLinkUncheckedUpdateManyWithoutWalletNestedInput, PaymentLinkCreateManyApplicationInputEnvelope, PaymentLinkCountOutputTypeCountPaymentAttemptsArgs, ... |
| `core-back/generated/prisma/models/PlatformSetting.ts` | PlatformSettingUncheckedUpdateWithoutApprovalRequestInput, PlatformSettingCreateNestedOneWithoutSecretsInput, PlatformSettingWhereUniqueInput, PlatformSettingUpdateArgs, PlatformSettingUncheckedUpdateManyWithoutApprovalRequestInput, ... |
| `core-back/generated/prisma/models/PlatformSettingSecret.ts` | PlatformSettingSecretWhereInput, PlatformSettingSecretUncheckedUpdateManyInput, PlatformSettingSecretUncheckedUpdateInput, PlatformSettingSecretScalarWhereInput, PlatformSettingSecretUncheckedUpdateManyWithoutSettingInput, ... |
| `core-back/generated/prisma/models/PollPolicy.ts` | PollPolicyUncheckedCreateInput, PollPolicyUncheckedUpdateInput, PollPolicyUpdateWithoutRouteInput, PollPolicyCreateNestedManyWithoutRouteInput, PollPolicyUncheckedUpdateManyWithoutRouteNestedInput, ... |
| `core-back/generated/prisma/models/PosScreen.ts` | PosScreenCreateNestedManyWithoutPosInput, PosScreenUncheckedUpdateInput, PosScreenUpdateWithoutPosInput, PosScreenUncheckedUpdateWithoutPosInput, PosScreenCreateManyPosInputEnvelope, ... |
| `core-back/generated/prisma/models/PosTerminal.ts` | PosTerminalCreateManyApplicationInput, PosTerminalUncheckedUpdateManyWithoutApplicationInput, PosTerminalUncheckedUpdateInput, PosTerminalUpdateToOneWithWhereWithoutScreensInput, PosTerminalUpdateManyWithoutApplicationNestedInput, ... |
| `core-back/generated/prisma/models/Rail.ts` | RailCreateOrConnectWithoutRoutesInput, RailUpdateToOneWithWhereWithoutManualInstructionsInput, RailUpsertWithoutFieldsInput, RailUpsertWithoutFlowsInput, RailUncheckedCreateWithoutPaymentAttemptsInput, ... |
| `core-back/generated/prisma/models/RailField.ts` | RailFieldUncheckedUpdateManyWithoutRailNestedInput, RailFieldUncheckedCreateInput, RailFieldCreateOrConnectWithoutRailInput, RailFieldUpdateManyAndReturnArgs, RailFieldCreateInput, ... |
| `core-back/generated/prisma/models/RailRoute.ts` | RailRouteCreateWithoutGatewayInput, RailRouteCreateWithoutPollPoliciesInput, RailRouteCreateNestedOneWithoutHealthProbesInput, RailRouteCreateNestedManyWithoutGatewayInput, RailRouteCreateManyRailInput, ... |
| `core-back/generated/prisma/models/ReconciliationItem.ts` | ReconciliationItemUncheckedUpdateInput, ReconciliationItemCreateManyAttemptInputEnvelope, ReconciliationItemListRelationFilter, ReconciliationItemCreateNestedManyWithoutRunInput, ReconciliationItemCreateManyRunInput, ... |
| `core-back/generated/prisma/models/ReconciliationRun.ts` | ReconciliationRunUncheckedCreateWithoutStatementSourceInput, ReconciliationRunCreateManyStorageObjectInputEnvelope, ReconciliationRunStatementSourceIdFileHashCompoundUniqueInput, ReconciliationRunCreateInput, ReconciliationRunUncheckedUpdateWithoutStorageObjectInput, ... |
| `core-back/generated/prisma/models/RedirectDefinition.ts` | RedirectDefinitionUncheckedUpdateManyInput, RedirectDefinitionUncheckedCreateNestedManyWithoutRouteInput, RedirectDefinitionCreateManyRouteInput, RedirectDefinitionCreateArgs, RedirectDefinitionUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/RegulatoryReport.ts` | RegulatoryReportUpdateWithoutOutputsInput, RegulatoryReportUpsertWithoutExternalSubmissionsInput, RegulatoryReportUpdateInput, RegulatoryReportCreateManyAmlCaseInputEnvelope, RegulatoryReportUpdateManyArgs, ... |
| `core-back/generated/prisma/models/RegulatoryReportOutput.ts` | RegulatoryReportOutputCreateManyStorageObjectInput, RegulatoryReportOutputWhereInput, RegulatoryReportOutputUncheckedUpdateManyWithoutReportInput, RegulatoryReportOutputUncheckedUpdateManyInput, RegulatoryReportOutputReportIdFormatRevisionCompoundUniqueInput, ... |
| `core-back/generated/prisma/models/RegulatoryReportSchema.ts` | RegulatoryReportSchemaUpsertArgs, RegulatoryReportSchemaUpdateWithoutDefaultBindingsInput, RegulatoryReportSchemaUpdateManyMutationInput, RegulatoryReportSchemaUpdateArgs, RegulatoryReportSchemaUpdateOneWithoutReportOutputsNestedInput, ... |
| `core-back/generated/prisma/models/RegulatoryRuleSchemaBinding.ts` | RegulatoryRuleSchemaBindingUpdateWithoutSchemaInput, RegulatoryRuleSchemaBindingUncheckedUpdateManyWithoutRuleNestedInput, RegulatoryRuleSchemaBindingUncheckedUpdateWithoutSchemaInput, RegulatoryRuleSchemaBindingUncheckedUpdateManyInput, RegulatoryRuleSchemaBindingUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/RegulatorySchemaDefaultBinding.ts` | RegulatorySchemaDefaultBindingUncheckedUpdateManyWithoutSchemaNestedInput, RegulatorySchemaDefaultBindingUpdateManyAndReturnArgs, RegulatorySchemaDefaultBindingUncheckedUpdateWithoutSchemaInput, RegulatorySchemaDefaultBindingCreateManySchemaInputEnvelope, RegulatorySchemaDefaultBindingListRelationFilter, ... |
| `core-back/generated/prisma/models/ReportAssetBundle.ts` | ReportAssetBundleCreateWithoutStorageObjectInput, ReportAssetBundleUncheckedCreateWithoutReportSpecsInput, ReportAssetBundleUpdateInput, ReportAssetBundleUpdateWithoutReportSpecsInput, ReportAssetBundleCreateOrConnectWithoutChromeSpecsInput, ... |
| `core-back/generated/prisma/models/ReportAssetBundleEntry.ts` | ReportAssetBundleEntryCreateManyBundleInputEnvelope, ReportAssetBundleEntryUncheckedUpdateManyInput, ReportAssetBundleEntryListRelationFilter, ReportAssetBundleEntryUpdateWithoutStorageObjectInput, ReportAssetBundleEntryUncheckedUpdateManyWithoutStorageObjectInput, ... |
| `core-back/generated/prisma/models/ReportChromeSpecRecord.ts` | ReportChromeSpecRecordCreateOrConnectWithoutAssetBundleInput, ReportChromeSpecRecordUpdateManyArgs, ReportChromeSpecRecordCreateManyAssetBundleInputEnvelope, ReportChromeSpecRecordUncheckedUpdateManyWithoutAssetBundleNestedInput, ReportChromeSpecRecordUpdateManyWithWhereWithoutAssetBundleInput, ... |
| `core-back/generated/prisma/models/ReportDefinitionSpecRecord.ts` | ReportDefinitionSpecRecordUpdateinferredRolesInput, ReportDefinitionSpecRecordUpdatesupportedLocalesInput, ReportDefinitionSpecRecordUpsertWithoutExecutionsInput, ReportDefinitionSpecRecordUpdateInput, ReportDefinitionSpecRecordUpdateToOneWithWhereWithoutExecutionsInput, ... |
| `core-back/generated/prisma/models/ReportExecutionAuditRecord.ts` | ReportExecutionAuditRecordCreateManyReportSpecInput, ReportExecutionAuditRecordUpdateManyMutationInput, ReportExecutionAuditRecordCreateManyReportSpecInputEnvelope, ReportExecutionAuditRecordCreateOrConnectWithoutReportSpecInput, ReportExecutionAuditRecordUpdateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/ReportingRule.ts` | ReportingRuleWhereUniqueInput, ReportingRuleListRelationFilter, ReportingRuleUpdateToOneWithWhereWithoutSchemaBindingsInput, ReportingRuleUncheckedUpdateInput, ReportingRuleUncheckedUpdateManyWithoutApprovalRequestNestedInput, ... |
| `core-back/generated/prisma/models/RmMerchantDailyStat.ts` | RmMerchantDailyStatUncheckedUpdateManyInput, RmMerchantDailyStatUncheckedUpdateInput, RmMerchantDailyStatSelectUpdateManyAndReturn, RmMerchantDailyStatUpdateManyAndReturnArgs, RmMerchantDailyStatUpdateInput, ... |
| `core-back/generated/prisma/models/RmRouteDailyVolume.ts` | RmRouteDailyVolumeUncheckedUpdateManyInput, RmRouteDailyVolumeSelectUpdateManyAndReturn, RmRouteDailyVolumeWhereInput, RmRouteDailyVolumeUpdateManyAndReturnArgs, RmRouteDailyVolumeUpdateManyMutationInput, ... |
| `core-back/generated/prisma/models/RouteHealthEvent.ts` | RouteHealthEventUncheckedCreateInput, RouteHealthEventUncheckedUpdateManyInput, RouteHealthEventUncheckedUpdateManyWithoutRouteNestedInput, RouteHealthEventScalarWhereInput, RouteHealthEventUpsertWithWhereUniqueWithoutRouteInput, ... |
| `core-back/generated/prisma/models/RouteHealthProbe.ts` | RouteHealthProbeUncheckedUpdateManyWithoutRouteNestedInput, RouteHealthProbeScalarWhereInput, EnumRouteHealthProbeMethodFieldUpdateOperationsInput, RouteHealthProbeUncheckedUpdateInput, RouteHealthProbeUncheckedUpdateWithoutRouteInput, ... |
| `core-back/generated/prisma/models/SandboxSyncAudit.ts` | SandboxSyncAuditUpdateInput, SandboxSyncAuditUpdateManyArgs, SandboxSyncAuditUpdateManyAndReturnArgs, SandboxSyncAuditUncheckedUpdateInput, SandboxSyncAuditSelectUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/SessionRevocation.ts` | SessionRevocationUpdateManyArgs, SessionRevocationSelectUpdateManyAndReturn, SessionRevocationUpdateManyMutationInput, SessionRevocationUpdateManyAndReturnArgs, SessionRevocationUncheckedUpdateManyInput |
| `core-back/generated/prisma/models/StatementSource.ts` | StatementSourceUncheckedUpdateManyWithoutGatewayInput, StatementSourceScalarWhereInput, StatementSourceUpdateManyWithWhereWithoutGatewayInput, StatementSourceUncheckedCreateWithoutReconciliationRunsInput, StatementSourceUpdateWithoutReconciliationRunsInput, ... |
| `core-back/generated/prisma/models/StatusRule.ts` | StatusRuleCreateManyGatewayVersionInput, StatusRuleCreateOrConnectWithoutGatewayVersionInput, StatusRuleUpdateArgs, EnumCanonicalStatusFieldUpdateOperationsInput, StatusRuleWhereInput, ... |
| `core-back/generated/prisma/models/StepOutput.ts` | StepOutputUpdateWithoutStepInput, StepOutputWhereUniqueInput, StepOutputWhereInput, StepOutputUpdateManyAndReturnArgs, StepOutputUncheckedCreateWithoutStepInput, ... |
| `core-back/generated/prisma/models/StepParameter.ts` | StepParameterListRelationFilter, StepParameterMaxAggregateOutputType, EnumStepParameterPlaceFieldUpdateOperationsInput, AggregateStepParameter, StepParameterUncheckedUpdateManyWithoutStepInput, ... |
| `core-back/generated/prisma/models/StorageObject.ts` | StorageObjectCountOutputTypeCountRegReportOutputsArgs, StorageObjectCreateOrConnectWithoutLocksInput, StorageObjectCountOutputTypeCountAmlCaseEvidencesArgs, StorageObjectCreateInput, StorageObjectUpsertWithoutLocksInput, ... |
| `core-back/generated/prisma/models/StorageObjectAccessLog.ts` | StorageObjectAccessLogCreateWithoutObjectInput, StorageObjectAccessLogCreateManyObjectInputEnvelope, StorageObjectAccessLogUpdateArgs, StorageObjectAccessLogUncheckedCreateNestedManyWithoutObjectInput, StorageObjectAccessLogCreateOrConnectWithoutObjectInput, ... |
| `core-back/generated/prisma/models/StorageObjectLock.ts` | StorageObjectLockUpdateManyAndReturnArgs, StorageObjectLockUncheckedUpdateManyWithoutObjectInput, StorageObjectLockUpsertWithWhereUniqueWithoutObjectInput, StorageObjectLockCreateNestedManyWithoutObjectInput, StorageObjectLockUncheckedCreateNestedManyWithoutObjectInput, ... |
| `core-back/generated/prisma/models/SystemExecutionPlane.ts` | SystemExecutionPlaneSelectUpdateManyAndReturn, SystemExecutionPlaneWhereInput, SystemExecutionPlaneUncheckedUpdateInput, SystemExecutionPlaneUpdateManyAndReturnArgs, SystemExecutionPlaneUpdateInput, ... |
| `core-back/generated/prisma/models/User.ts` | UserUncheckedCreateWithoutCancelledGatewayInquiriesInput, UserCreateOrConnectWithoutKybRevalidationRequestsInput, UserUncheckedUpdateManyWithoutMerchantNestedInput, UserUpsertWithoutAmlCasesInput, UserUpsertWithoutScheduledGatewayInquiriesInput, ... |
| `core-back/generated/prisma/models/UserIdentity.ts` | EnumIdentityKindFieldUpdateOperationsInput, UserIdentityUncheckedUpdateManyWithoutUserInput, UserIdentityCreateNestedManyWithoutUserInput, UserIdentityUpdateInput, UserIdentityUpdateWithoutUserInput, ... |
| `core-back/generated/prisma/models/VelocityRule.ts` | VelocityRuleUpdateInput, VelocityRuleUncheckedUpdateManyWithoutApprovalRequestInput, VelocityRuleUpdateManyWithoutApprovalRequestNestedInput, VelocityRuleUncheckedCreateWithoutApprovalRequestInput, VelocityRuleUncheckedUpdateManyInput, ... |
| `core-back/generated/prisma/models/Wallet.ts` | WalletCreateNestedOneWithoutCashoutRequestsInput, WalletWhereInput, WalletUpdateManyWithoutMerchantNestedInput, WalletCreateOrConnectWithoutGlAccountInput, WalletCreateNestedManyWithoutMerchantInput, ... |
| `core-back/generated/prisma/models/WidgetDefinition.ts` | WidgetDefinitionUpdateManyWithWhereWithoutRouteInput, WidgetDefinitionCreateManyRouteInput, EnumWidgetKindFieldUpdateOperationsInput, WidgetDefinitionUncheckedUpdateManyWithoutRouteNestedInput, WidgetDefinitionUncheckedUpdateWithoutRouteInput, ... |
| `core-back/generated/prisma/models/WorkerCursor.ts` | WorkerCursorUncheckedUpdateInput, WorkerCursorSelectUpdateManyAndReturn, WorkerCursorUpdateManyMutationInput, WorkerCursorUpdateManyArgs, WorkerCursorUpdateManyAndReturnArgs, ... |
| `core-back/lib/communication/policy.ts` | NotificationChannel |
| `core-back/lib/objectStorageSdk/blobStore.ts` | StorageBucketTier |
| `core-back/lib/objectStorageSdk/types.ts` | NamespacePolicy |
| `core-back/prisma/syntheticSeeder/generators/09_operatorCasesGenerator.ts` | OperatorCaseKind |
| `core-back/test/automation/regulatory-reports.test.ts` | record, id, evaluator.listRules, conditions |
| `core-back/test/engine/visible-rails.test.ts` | TestCredentialSet, CredentialStatus |
| `core-back/test/reporting-rule-evaluator.test.ts` | sequence, data, createSource, evaluator.now, rule, ... |
| `merchant-front/src/components/guide/MerchantFeeCalculator.tsx` | patch, update, FeeBearer, MerchantFeeCalculatorForm |

## Connected Communities

- **test +36 dirs** (4 cross-edges)
- **engine/compliance · isScheduledReturnRule** (2 cross-edges)
- **test +67 dirs** (1 cross-edges)
- **test +225 dirs** (1 cross-edges)
- **e2e/admin +191 dirs** (1 cross-edges)
- **api/protected +17 dirs** (1 cross-edges)
- **api/internal +70 dirs** (1 cross-edges)
- **engine/workers +1 dirs · RegulatoryReportWorker** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-2133")
explore(operation:"context", task:"understand prisma/models +26 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
