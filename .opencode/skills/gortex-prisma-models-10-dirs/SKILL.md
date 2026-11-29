---
name: gortex-prisma-models-10-dirs
description: "Work in the prisma/models +10 dirs area — 5465 symbols across 135 files (90% cohesion)"
---

# prisma/models +10 dirs

5465 symbols | 135 files | 90% cohesion

## When to Use

Use this skill when working on files in:
- `admin-front/src/forms/FiltersContainer/index.tsx`
- `admin-front/src/utils/common/index.ts`
- `admin-front/src/utils/rks/index.ts`
- `checkout-front/src/utils/common/index.ts`
- `core-back/api/internal/adminCommerce.ts`
- `core-back/generated/prisma/browser.ts`
- `core-back/generated/prisma/client.ts`
- `core-back/generated/prisma/commonInputTypes.ts`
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
- `core-back/test/academy-progress.test.ts`
- `merchant-front/src/forms/FiltersContainer/index.tsx`
- `merchant-front/src/utils/common/index.ts`

## Key Files

| File | Symbols |
|------|---------|
| `admin-front/src/forms/FiltersContainer/index.tsx` | FilterField |
| `admin-front/src/utils/common/index.ts` | JsonObject, JsonArray |
| `admin-front/src/utils/rks/index.ts` | Key |
| `checkout-front/src/utils/common/index.ts` | JsonObject, JsonArray |
| `core-back/api/internal/adminCommerce.ts` | PaymentLinkRow, PosTerminalRow |
| `core-back/generated/prisma/browser.ts` | AcademyCertificate, StorageObject, RouteHealthProbe, PollPolicy, CommunicationChannelStatus, ... |
| `core-back/generated/prisma/client.ts` | OAuthState, MerchantReportAssetBundle, ExternalSubmission, Wallet, ReportChromeSpecRecord, ... |
| `core-back/generated/prisma/commonInputTypes.ts` | SortOrderInput |
| `core-back/generated/prisma/internal/prismaNamespace.ts` | TypeMapCb, SelectSubset, TupleToUnion, PickEnumerable, BatchPayload, ... |
| `core-back/generated/prisma/models/AcademyCertificate.ts` | AcademyCertificateSelect, AcademyCertificateMaxOrderByAggregateInput, AcademyCertificateIncludeUpdateManyAndReturn, AcademyCertificateCreateManyArgs, AcademyCertificateDeleteArgs, ... |
| `core-back/generated/prisma/models/AccessToken.ts` | AccessTokenMinAggregateOutputType, AccessTokenCreateArgs, AccessTokenFieldRefs, AccessTokenDelegate, AccessTokenAggregateArgs, ... |
| `core-back/generated/prisma/models/AccessTokenIp.ts` | AccessTokenIpCreateManyArgs, $AccessTokenIpPayload, AccessTokenIpCountAggregateOutputType, AccessTokenIpSelectCreateManyAndReturn, Prisma__AccessTokenIpClient, ... |
| `core-back/generated/prisma/models/Adjustment.ts` | AdjustmentMinOrderByAggregateInput, Prisma__AdjustmentClient, AdjustmentCountArgs, AdjustmentMaxAggregateOutputType, $AdjustmentPayload, ... |
| `core-back/generated/prisma/models/AmlCase.ts` | AmlCaseGetPayload, AmlCaseMaxAggregateInputType, AmlCaseSelectUpdateManyAndReturn, AmlCaseAvgAggregateInputType, AmlCaseOrderByWithAggregationInput, ... |
| `core-back/generated/prisma/models/AmlCaseEvidence.ts` | AmlCaseEvidenceCreateManyArgs, AmlCaseEvidenceMinAggregateOutputType, GetAmlCaseEvidenceAggregateType, AmlCaseEvidenceMaxOrderByAggregateInput, GetAmlCaseEvidenceGroupByPayload, ... |
| `core-back/generated/prisma/models/AmlRule.ts` | AmlRuleMinOrderByAggregateInput, AmlRuleMaxAggregateInputType, AmlRuleAvgAggregateInputType, AmlRuleCountOrderByAggregateInput, AmlRuleSelectUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/AmlScreening.ts` | AmlScreeningSelectCreateManyAndReturn, AmlScreeningCreateManyAndReturnArgs, AmlScreeningFindManyArgs, AmlScreeningModel, AmlScreeningCountArgs, ... |
| `core-back/generated/prisma/models/AmlScreeningMatch.ts` | AmlScreeningMatchSelectUpdateManyAndReturn, AmlScreeningMatchMinAggregateOutputType, AmlScreeningMatchMaxAggregateOutputType, AmlScreeningMatchCreateManyArgs, AmlScreeningMatchSumAggregateInputType, ... |
| `core-back/generated/prisma/models/Application.ts` | ApplicationDefaultArgs, Application$commissionProfilesArgs, GetApplicationGroupByPayload, ApplicationCountAggregateOutputType, ApplicationCountAggregateInputType, ... |
| `core-back/generated/prisma/models/ApprovalRequest.ts` | ApprovalRequestDefaultArgs, ApprovalRequest$operatorCasesArgs, ApprovalRequestFindFirstArgs, ApprovalRequestMinOrderByAggregateInput, ApprovalRequestCountOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/Asset.ts` | AssetMaxAggregateOutputType, AssetMinOrderByAggregateInput, Prisma__AssetClient, AssetCreateManyAndReturnArgs, AssetMinAggregateOutputType, ... |
| `core-back/generated/prisma/models/AttemptGroup.ts` | AttemptGroupIncludeUpdateManyAndReturn, AttemptGroupAvgAggregateOutputType, AttemptGroupCountOutputTypeCountPaymentAttemptsArgs, AttemptGroup$paymentAttemptsArgs, Prisma__AttemptGroupClient, ... |
| `core-back/generated/prisma/models/AttemptStepLog.ts` | AttemptStepLogGetPayload, AttemptStepLogMinOrderByAggregateInput, AttemptStepLogSumOrderByAggregateInput, AttemptStepLogSelectUpdateManyAndReturn, GetAttemptStepLogGroupByPayload, ... |
| `core-back/generated/prisma/models/AuditChainAnchor.ts` | AuditChainAnchorAvgOrderByAggregateInput, AuditChainAnchorCreateInput, AuditChainAnchorDefaultArgs, AuditChainAnchorMaxAggregateOutputType, AuditChainAnchorUpsertArgs, ... |
| `core-back/generated/prisma/models/AuditLog.ts` | AuditLogOmit, AuditLogSelectCreateManyAndReturn, AuditLogOrderByWithRelationInput, AuditLogMinAggregateInputType, AuditLogFieldRefs, ... |
| `core-back/generated/prisma/models/AuditOutbox.ts` | AuditOutboxDelegate, AuditOutboxGroupByArgs, AuditOutboxCreateManyAndReturnArgs, GetAuditOutboxAggregateType, AuditOutboxCountAggregateInputType, ... |
| `core-back/generated/prisma/models/BackgroundJob.ts` | BackgroundJobAggregateArgs, BackgroundJobOrderByWithAggregationInput, $BackgroundJobPayload, BackgroundJobMinAggregateOutputType, BackgroundJobMaxAggregateOutputType, ... |
| `core-back/generated/prisma/models/BackupCatalogRun.ts` | BackupCatalogRunCountAggregateOutputType, BackupCatalogRunOmit, BackupCatalogRunModel, BackupCatalogRunCreateArgs, BackupCatalogRunFindFirstArgs, ... |
| `core-back/generated/prisma/models/BackupRestoreDrill.ts` | BackupRestoreDrillDeleteArgs, BackupRestoreDrillCountOrderByAggregateInput, GetBackupRestoreDrillAggregateType, Prisma__BackupRestoreDrillClient, BackupRestoreDrillMaxOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/BeneficialOwner.ts` | BeneficialOwnerCreateManyInput, BeneficialOwnerSelectUpdateManyAndReturn, BeneficialOwnerSumOrderByAggregateInput, BeneficialOwnerAggregateArgs, Prisma__BeneficialOwnerClient, ... |
| `core-back/generated/prisma/models/CashoutRequest.ts` | CashoutRequestMinOrderByAggregateInput, GetCashoutRequestGroupByPayload, CashoutRequestAvgAggregateOutputType, CashoutRequestCreateArgs, CashoutRequestAvgOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/CommissionProfile.ts` | CommissionProfileCountAggregateInputType, CommissionProfileMaxAggregateOutputType, CommissionProfile$approvalRequestArgs, CommissionProfileSumAggregateInputType, CommissionProfileOrderByRelationAggregateInput, ... |
| `core-back/generated/prisma/models/CommunicationChannelStatus.ts` | CommunicationChannelStatusSelectCreateManyAndReturn, CommunicationChannelStatusMinAggregateInputType, CommunicationChannelStatusMaxAggregateInputType, CommunicationChannelStatusCountArgs, AggregateCommunicationChannelStatus, ... |
| `core-back/generated/prisma/models/ConfirmationChannel.ts` | ConfirmationChannelFindFirstOrThrowArgs, AggregateConfirmationChannel, ConfirmationChannelSelect, ConfirmationChannel$inboundEventsArgs, ConfirmationChannelCountAggregateOutputType, ... |
| `core-back/generated/prisma/models/CredentialSet.ts` | CredentialSetDelegate, CredentialSetFindFirstOrThrowArgs, CredentialSetMaxAggregateInputType, CredentialSetFieldRefs, CredentialSetCreateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/CryptoProfile.ts` | CryptoProfileCountAggregateInputType, CryptoProfileDeleteArgs, CryptoProfileOrderByWithRelationInput, CryptoProfileCreateArgs, CryptoProfileMinOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/DeadlineStage.ts` | DeadlineStageOmit, DeadlineStageCreateManyArgs, DeadlineStageMinOrderByAggregateInput, DeadlineStageDelegate, DeadlineStageOrderByWithRelationInput, ... |
| `core-back/generated/prisma/models/DetailChangeLog.ts` | DetailChangeLogFindFirstArgs, DetailChangeLogCountOrderByAggregateInput, DetailChangeLogIncludeCreateManyAndReturn, DetailChangeLogCountArgs, DetailChangeLogMinOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/Dispute.ts` | DisputeCountArgs, DisputeAvgAggregateOutputType, DisputeCountOutputTypeSelect, DisputeGetPayload, DisputeFindManyArgs, ... |
| `core-back/generated/prisma/models/DisputeAttachment.ts` | DisputeAttachmentUpsertArgs, DisputeAttachmentOmit, DisputeAttachmentIncludeUpdateManyAndReturn, DisputeAttachmentDefaultArgs, DisputeAttachmentOrderByWithAggregationInput, ... |
| `core-back/generated/prisma/models/ErrorMap.ts` | ErrorMapMinAggregateOutputType, ErrorMapMaxAggregateOutputType, ErrorMapCountAggregateInputType, ErrorMapOrderByRelationAggregateInput, ErrorMapIncludeCreateManyAndReturn, ... |
| `core-back/generated/prisma/models/ExternalFilingAdapter.ts` | ExternalFilingAdapterAvgAggregateInputType, ExternalFilingAdapterOmit, ExternalFilingAdapterFindUniqueArgs, ExternalFilingAdapterMaxAggregateInputType, ExternalFilingAdapterMinAggregateOutputType, ... |
| `core-back/generated/prisma/models/ExternalSubmission.ts` | ExternalSubmissionSumAggregateOutputType, ExternalSubmissionInclude, ExternalSubmissionSelectCreateManyAndReturn, ExternalSubmissionUncheckedCreateInput, ExternalSubmissionOrderByRelationAggregateInput, ... |
| `core-back/generated/prisma/models/Flow.ts` | $FlowPayload, FlowCreateManyInput, FlowOrderByRelationAggregateInput, FlowModel, FlowCreateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/FlowStep.ts` | FlowStepAggregateArgs, FlowStepDeleteManyArgs, FlowStepMinAggregateInputType, FlowStepMaxOrderByAggregateInput, FlowStepGroupByOutputType, ... |
| `core-back/generated/prisma/models/Gateway.ts` | GatewayMaxAggregateInputType, GatewayCountArgs, GatewayFindManyArgs, GetGatewayGroupByPayload, GatewayGroupByOutputType, ... |
| `core-back/generated/prisma/models/GatewayAuth.ts` | GatewayAuthMinOrderByAggregateInput, GetGatewayAuthGroupByPayload, GatewayAuthMinAggregateOutputType, GatewayAuthCountAggregateInputType, GatewayAuthIncludeCreateManyAndReturn, ... |
| `core-back/generated/prisma/models/GatewayEnvironment.ts` | GatewayEnvironmentMinOrderByAggregateInput, GatewayEnvironmentIncludeUpdateManyAndReturn, GatewayEnvironmentCreateManyAndReturnArgs, $GatewayEnvironmentPayload, GatewayEnvironmentOrderByRelationAggregateInput, ... |
| `core-back/generated/prisma/models/GatewayHealthSample.ts` | Prisma__GatewayHealthSampleClient, GatewayHealthSampleIncludeUpdateManyAndReturn, GatewayHealthSampleMinAggregateOutputType, GatewayHealthSampleCountAggregateOutputType, GatewayHealthSampleSumAggregateOutputType, ... |
| `core-back/generated/prisma/models/GatewayInquirySchedule.ts` | GatewayInquiryScheduleSumOrderByAggregateInput, GatewayInquiryScheduleSelectCreateManyAndReturn, GatewayInquiryScheduleGroupByArgs, GatewayInquiryScheduleOrderByRelationAggregateInput, GatewayInquiryScheduleAvgOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/GatewaySetting.ts` | GatewaySettingCreateManyAndReturnArgs, GetGatewaySettingAggregateType, GatewaySettingCountArgs, AggregateGatewaySetting, GatewaySettingAggregateArgs, ... |
| `core-back/generated/prisma/models/GatewayVersion.ts` | GatewayVersionOrderByWithRelationInput, GatewayVersionInclude, GatewayVersionCountAggregateInputType, GatewayVersionFindUniqueArgs, GatewayVersionFindUniqueOrThrowArgs, ... |
| `core-back/generated/prisma/models/GatewayVersionEvidence.ts` | GatewayVersionEvidenceCreateManyAndReturnArgs, Prisma__GatewayVersionEvidenceClient, GatewayVersionEvidenceGroupByArgs, GatewayVersionEvidenceAggregateArgs, GatewayVersionEvidenceCountArgs, ... |
| `core-back/generated/prisma/models/GlAccount.ts` | GlAccountCountArgs, GlAccountMaxOrderByAggregateInput, GlAccountSumAggregateOutputType, GlAccountCountAggregateOutputType, GlAccountFindFirstOrThrowArgs, ... |
| `core-back/generated/prisma/models/GlAccountShard.ts` | GlAccountShardSelect, GlAccountShard$repairsArgs, GlAccountShardInclude, GlAccountShardMaxAggregateInputType, AggregateGlAccountShard, ... |
| `core-back/generated/prisma/models/GlShardCheckpoint.ts` | GlShardCheckpointFieldRefs, GlShardCheckpointMinAggregateInputType, GlShardCheckpointCreateManyArgs, GlShardCheckpointAvgOrderByAggregateInput, GlShardCheckpointDelegate, ... |
| `core-back/generated/prisma/models/GlShardRepair.ts` | GlShardRepairOrderByRelationAggregateInput, GlShardRepairCountAggregateOutputType, GlShardRepairDefaultArgs, $GlShardRepairPayload, GlShardRepairMaxAggregateOutputType, ... |
| `core-back/generated/prisma/models/InboundEvent.ts` | $InboundEventPayload, InboundEventCreateManyArgs, InboundEventFindUniqueArgs, GetInboundEventAggregateType, InboundEventMinAggregateInputType, ... |
| `core-back/generated/prisma/models/Incident.ts` | IncidentCreateManyAndReturnArgs, IncidentMinAggregateInputType, GetIncidentGroupByPayload, IncidentOrderByWithAggregationInput, IncidentFindFirstOrThrowArgs, ... |
| `core-back/generated/prisma/models/IncidentActionItem.ts` | IncidentActionItemOrderByRelationAggregateInput, IncidentActionItemMaxAggregateInputType, IncidentActionItemAggregateArgs, $IncidentActionItemPayload, IncidentActionItemDelegate, ... |
| `core-back/generated/prisma/models/IncidentCommunication.ts` | Prisma__IncidentCommunicationClient, IncidentCommunicationIncludeCreateManyAndReturn, IncidentCommunicationMaxOrderByAggregateInput, IncidentCommunicationGroupByArgs, IncidentCommunicationMinOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/IncidentLink.ts` | IncidentLinkOrderByWithAggregationInput, IncidentLinkIncludeUpdateManyAndReturn, IncidentLinkMaxAggregateOutputType, IncidentLinkOrderByRelationAggregateInput, IncidentLinkCreateManyInput, ... |
| `core-back/generated/prisma/models/IncidentResponder.ts` | GetIncidentResponderGroupByPayload, IncidentResponderDelegate, IncidentResponderSelectUpdateManyAndReturn, IncidentResponderCreateManyInput, IncidentResponderMinOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/IncidentTimelineEntry.ts` | IncidentTimelineEntryOrderByWithAggregationInput, IncidentTimelineEntryCountAggregateInputType, IncidentTimelineEntryCountAggregateOutputType, IncidentTimelineEntryDelegate, GetIncidentTimelineEntryGroupByPayload, ... |
| `core-back/generated/prisma/models/JoinRequest.ts` | JoinRequestMinAggregateOutputType, JoinRequestOrderByWithAggregationInput, JoinRequestSumOrderByAggregateInput, JoinRequestCountOutputTypeDefaultArgs, JoinRequestOrderByRelationAggregateInput, ... |
| `core-back/generated/prisma/models/JournalEntry.ts` | JournalEntryGroupByArgs, JournalEntry$paymentAttemptsArgs, JournalEntryCreateArgs, JournalEntryCountOrderByAggregateInput, JournalEntryOmit, ... |
| `core-back/generated/prisma/models/JournalLine.ts` | JournalLineMaxAggregateOutputType, JournalLineFindFirstOrThrowArgs, JournalLineCountAggregateOutputType, JournalLineDeleteArgs, JournalLineCreateArgs, ... |
| `core-back/generated/prisma/models/KybDocument.ts` | KybDocumentFieldRefs, KybDocumentSelectCreateManyAndReturn, KybDocumentGroupByOutputType, AggregateKybDocument, KybDocumentIncludeUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/KybRevalidationRequest.ts` | KybRevalidationRequestSelectUpdateManyAndReturn, KybRevalidationRequestFindUniqueOrThrowArgs, KybRevalidationRequestSelect, KybRevalidationRequestCreateManyArgs, Prisma__KybRevalidationRequestClient, ... |
| `core-back/generated/prisma/models/ManualInstruction.ts` | ManualInstructionModel, ManualInstructionIncludeCreateManyAndReturn, ManualInstructionDelegate, Prisma__ManualInstructionClient, ManualInstructionSumAggregateInputType, ... |
| `core-back/generated/prisma/models/Merchant.ts` | MerchantInclude, GetMerchantGroupByPayload, MerchantCreateManyArgs, MerchantGroupByArgs, MerchantFieldRefs, ... |
| `core-back/generated/prisma/models/MerchantReportAssetBundle.ts` | MerchantReportAssetBundleSumAggregateInputType, MerchantReportAssetBundleMaxAggregateInputType, $MerchantReportAssetBundlePayload, MerchantReportAssetBundleCountAggregateInputType, Prisma__MerchantReportAssetBundleClient, ... |
| `core-back/generated/prisma/models/MerchantReportChromeSpecRecord.ts` | MerchantReportChromeSpecRecord$assetBundleArgs, MerchantReportChromeSpecRecordMinOrderByAggregateInput, MerchantReportChromeSpecRecordAggregateArgs, MerchantReportChromeSpecRecordCountAggregateInputType, MerchantReportChromeSpecRecordCreateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/MerchantReportExecutionAudit.ts` | GetMerchantReportExecutionAuditGroupByPayload, MerchantReportExecutionAuditMaxOrderByAggregateInput, MerchantReportExecutionAuditDeleteManyArgs, MerchantReportExecutionAuditGroupByOutputType, GetMerchantReportExecutionAuditAggregateType, ... |
| `core-back/generated/prisma/models/MerchantReportRateEvent.ts` | MerchantReportRateEventCountArgs, MerchantReportRateEventFindManyArgs, $MerchantReportRateEventPayload, MerchantReportRateEventCreateManyAndReturnArgs, MerchantReportRateEventUncheckedUpdateInput, ... |
| `core-back/generated/prisma/models/MerchantReportSpecRecord.ts` | MerchantReportSpecRecordIncludeCreateManyAndReturn, MerchantReportSpecRecordOrderByRelationAggregateInput, MerchantReportSpecRecord$assetBundleArgs, MerchantReportSpecRecordCountArgs, MerchantReportSpecRecordDeleteManyArgs, ... |
| `core-back/generated/prisma/models/MerchantReportStudioStatus.ts` | MerchantReportStudioStatusGetPayload, MerchantReportStudioStatusFindUniqueOrThrowArgs, MerchantReportStudioStatusWhereUniqueInput, GetMerchantReportStudioStatusAggregateType, GetMerchantReportStudioStatusGroupByPayload, ... |
| `core-back/generated/prisma/models/MerchantWebhookDelivery.ts` | MerchantWebhookDeliveryMinAggregateInputType, MerchantWebhookDeliveryCreateManyAndReturnArgs, MerchantWebhookDeliveryMinOrderByAggregateInput, MerchantWebhookDeliveryCountAggregateInputType, MerchantWebhookDeliveryOrderByWithAggregationInput, ... |
| `core-back/generated/prisma/models/MerchantWebhookEndpoint.ts` | MerchantWebhookEndpointGetPayload, MerchantWebhookEndpointCountArgs, MerchantWebhookEndpointDelegate, MerchantWebhookEndpointFindFirstOrThrowArgs, MerchantWebhookEndpointMaxOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/MfaChallenge.ts` | MfaChallengeMaxAggregateOutputType, MfaChallengeCreateManyAndReturnArgs, GetMfaChallengeGroupByPayload, MfaChallengeCountAggregateInputType, MfaChallengeIncludeUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/Notification.ts` | NotificationOrderByWithAggregationInput, NotificationAvgAggregateOutputType, NotificationGroupByOutputType, NotificationDefaultArgs, NotificationFindManyArgs, ... |
| `core-back/generated/prisma/models/NotificationTemplate.ts` | NotificationTemplateMinOrderByAggregateInput, GetNotificationTemplateGroupByPayload, NotificationTemplateAggregateArgs, NotificationTemplateCreateManyInput, NotificationTemplateCountAggregateInputType, ... |
| `core-back/generated/prisma/models/OAuthLoginTicket.ts` | OAuthLoginTicketCreateManyAndReturnArgs, OAuthLoginTicketDeleteManyArgs, $OAuthLoginTicketPayload, OAuthLoginTicketCountAggregateInputType, OAuthLoginTicketMinAggregateOutputType, ... |
| `core-back/generated/prisma/models/OAuthState.ts` | OAuthStateCountAggregateInputType, OAuthStateMinOrderByAggregateInput, OAuthStateFindUniqueArgs, OAuthStateDeleteManyArgs, OAuthStateCreateManyInput, ... |
| `core-back/generated/prisma/models/OperatorCase.ts` | OperatorCaseSelect, OperatorCaseFindFirstArgs, OperatorCaseMaxAggregateOutputType, OperatorCaseMinAggregateOutputType, OperatorCaseCreateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/OperatorCaseEvent.ts` | OperatorCaseEventIncludeCreateManyAndReturn, OperatorCaseEventDeleteManyArgs, $OperatorCaseEventPayload, OperatorCaseEventFieldRefs, GetOperatorCaseEventAggregateType, ... |
| `core-back/generated/prisma/models/OperatorCaseLink.ts` | OperatorCaseLinkModel, OperatorCaseLinkIncludeCreateManyAndReturn, OperatorCaseLinkMaxOrderByAggregateInput, OperatorCaseLinkOrderByWithAggregationInput, OperatorCaseLinkCountAggregateInputType, ... |
| `core-back/generated/prisma/models/OutboxEvent.ts` | OutboxEventMaxAggregateInputType, OutboxEventSelect, OutboxEventAvgOrderByAggregateInput, OutboxEventCountArgs, OutboxEventCountAggregateInputType, ... |
| `core-back/generated/prisma/models/PaymentAttempt.ts` | PaymentAttemptMinAggregateInputType, PaymentAttemptAggregateArgs, PaymentAttemptOmit, PaymentAttemptFindUniqueArgs, PaymentAttemptFindFirstArgs, ... |
| `core-back/generated/prisma/models/PaymentLink.ts` | PaymentLinkDeleteArgs, PaymentLinkGroupByArgs, PaymentLinkSelect, PaymentLinkCountArgs, PaymentLinkIncludeUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/PlatformSetting.ts` | PlatformSettingAvgAggregateInputType, PlatformSettingIncludeUpdateManyAndReturn, PlatformSettingCountAggregateInputType, PlatformSettingAvgAggregateOutputType, PlatformSettingMaxOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/PlatformSettingSecret.ts` | PlatformSettingSecretMaxAggregateInputType, PlatformSettingSecretMinAggregateInputType, PlatformSettingSecretSumOrderByAggregateInput, GetPlatformSettingSecretAggregateType, PlatformSettingSecretCreateManyArgs, ... |
| `core-back/generated/prisma/models/PollPolicy.ts` | PollPolicyMinAggregateInputType, PollPolicyFieldRefs, Prisma__PollPolicyClient, PollPolicyOrderByRelationAggregateInput, PollPolicyModel, ... |
| `core-back/generated/prisma/models/PosScreen.ts` | PosScreenIncludeCreateManyAndReturn, PosScreenSelectCreateManyAndReturn, PosScreenCountArgs, PosScreenCountOrderByAggregateInput, PosScreenIncludeUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/PosTerminal.ts` | PosTerminalCreateManyInput, PosTerminalIncludeUpdateManyAndReturn, PosTerminalMaxAggregateOutputType, GetPosTerminalAggregateType, $PosTerminalPayload, ... |
| `core-back/generated/prisma/models/Rail.ts` | RailSelectCreateManyAndReturn, RailFindUniqueOrThrowArgs, RailCountAggregateInputType, RailCreateManyAndReturnArgs, GetRailGroupByPayload, ... |
| `core-back/generated/prisma/models/RailField.ts` | RailFieldGroupByArgs, RailFieldDeleteManyArgs, RailFieldFindFirstOrThrowArgs, RailFieldSumOrderByAggregateInput, GetRailFieldAggregateType, ... |
| `core-back/generated/prisma/models/RailRoute.ts` | RailRouteAggregateArgs, RailRouteFindFirstOrThrowArgs, RailRouteCountArgs, GetRailRouteGroupByPayload, RailRouteCountAggregateInputType, ... |
| `core-back/generated/prisma/models/ReconciliationItem.ts` | ReconciliationItemFindUniqueOrThrowArgs, GetReconciliationItemAggregateType, ReconciliationItemDefaultArgs, ReconciliationItemMaxAggregateInputType, ReconciliationItemDeleteArgs, ... |
| `core-back/generated/prisma/models/ReconciliationRun.ts` | ReconciliationRunDefaultArgs, ReconciliationRunGetPayload, ReconciliationRunDelegate, ReconciliationRunCountAggregateInputType, ReconciliationRunOrderByWithAggregationInput, ... |
| `core-back/generated/prisma/models/RedirectDefinition.ts` | RedirectDefinitionCountAggregateInputType, RedirectDefinitionCreateManyInput, Prisma__RedirectDefinitionClient, RedirectDefinitionOrderByRelationAggregateInput, RedirectDefinitionMaxAggregateInputType, ... |
| `core-back/generated/prisma/models/RegulatoryReport.ts` | RegulatoryReportDelegate, RegulatoryReportCountArgs, RegulatoryReportDeleteArgs, RegulatoryReportFindFirstArgs, RegulatoryReportOrderByRelationAggregateInput, ... |
| `core-back/generated/prisma/models/RegulatoryReportOutput.ts` | RegulatoryReportOutputOmit, RegulatoryReportOutputFindFirstOrThrowArgs, RegulatoryReportOutputSelect, RegulatoryReportOutputCountArgs, RegulatoryReportOutput$storageObjectArgs, ... |
| `core-back/generated/prisma/models/RegulatoryReportSchema.ts` | RegulatoryReportSchemaModel, RegulatoryReportSchemaCountOrderByAggregateInput, RegulatoryReportSchemaCreateArgs, RegulatoryReportSchemaFindFirstArgs, RegulatoryReportSchemaFindFirstOrThrowArgs, ... |
| `core-back/generated/prisma/models/RegulatoryRuleSchemaBinding.ts` | RegulatoryRuleSchemaBindingFieldRefs, RegulatoryRuleSchemaBindingCountOrderByAggregateInput, $RegulatoryRuleSchemaBindingPayload, RegulatoryRuleSchemaBindingCountAggregateInputType, RegulatoryRuleSchemaBindingMinAggregateInputType, ... |
| `core-back/generated/prisma/models/RegulatorySchemaDefaultBinding.ts` | RegulatorySchemaDefaultBindingMaxOrderByAggregateInput, RegulatorySchemaDefaultBindingMaxAggregateOutputType, RegulatorySchemaDefaultBindingMaxAggregateInputType, RegulatorySchemaDefaultBindingCountArgs, RegulatorySchemaDefaultBindingCountAggregateOutputType, ... |
| `core-back/generated/prisma/models/ReportAssetBundle.ts` | ReportAssetBundleSumOrderByAggregateInput, ReportAssetBundleDelegate, ReportAssetBundleAvgAggregateInputType, ReportAssetBundleAvgOrderByAggregateInput, ReportAssetBundleMaxAggregateOutputType, ... |
| `core-back/generated/prisma/models/ReportAssetBundleEntry.ts` | ReportAssetBundleEntryAvgAggregateInputType, ReportAssetBundleEntrySumOrderByAggregateInput, ReportAssetBundleEntryCreateManyArgs, ReportAssetBundleEntryGroupByOutputType, ReportAssetBundleEntryDelegate, ... |
| `core-back/generated/prisma/models/ReportChromeSpecRecord.ts` | ReportChromeSpecRecordMinOrderByAggregateInput, ReportChromeSpecRecordMaxAggregateOutputType, ReportChromeSpecRecordGroupByOutputType, GetReportChromeSpecRecordGroupByPayload, ReportChromeSpecRecordCountOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/ReportDefinitionSpecRecord.ts` | ReportDefinitionSpecRecordModel, ReportDefinitionSpecRecordFindUniqueArgs, ReportDefinitionSpecRecordCountAggregateInputType, ReportDefinitionSpecRecordOrderByWithRelationInput, ReportDefinitionSpecRecordMinOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/ReportExecutionAuditRecord.ts` | ReportExecutionAuditRecordSumOrderByAggregateInput, GetReportExecutionAuditRecordGroupByPayload, ReportExecutionAuditRecordSumAggregateOutputType, ReportExecutionAuditRecordCountAggregateInputType, ReportExecutionAuditRecordMaxOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/ReportingRule.ts` | ReportingRuleSelectUpdateManyAndReturn, ReportingRuleOrderByRelationAggregateInput, ReportingRule$approvalRequestArgs, GetReportingRuleAggregateType, ReportingRuleCreateManyAndReturnArgs, ... |
| `core-back/generated/prisma/models/RmMerchantDailyStat.ts` | RmMerchantDailyStatMinOrderByAggregateInput, RmMerchantDailyStatMaxAggregateInputType, GetRmMerchantDailyStatGroupByPayload, RmMerchantDailyStatDeleteManyArgs, RmMerchantDailyStatCountAggregateOutputType, ... |
| `core-back/generated/prisma/models/RmRouteDailyVolume.ts` | RmRouteDailyVolumeCountArgs, RmRouteDailyVolumeDeleteManyArgs, RmRouteDailyVolumeMinOrderByAggregateInput, RmRouteDailyVolumeSumAggregateInputType, RmRouteDailyVolumeCreateManyArgs, ... |
| `core-back/generated/prisma/models/RouteHealthEvent.ts` | RouteHealthEventSelectUpdateManyAndReturn, RouteHealthEventGroupByOutputType, RouteHealthEventCountOrderByAggregateInput, RouteHealthEventMaxAggregateInputType, RouteHealthEventIncludeUpdateManyAndReturn, ... |
| `core-back/generated/prisma/models/RouteHealthProbe.ts` | RouteHealthProbeUpdateManyAndReturnArgs, RouteHealthProbeMaxOrderByAggregateInput, RouteHealthProbeMinOrderByAggregateInput, RouteHealthProbeMaxAggregateInputType, RouteHealthProbeSumOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/SandboxSyncAudit.ts` | SandboxSyncAuditSumOrderByAggregateInput, SandboxSyncAuditSumAggregateOutputType, GetSandboxSyncAuditGroupByPayload, SandboxSyncAuditSelectCreateManyAndReturn, SandboxSyncAuditCountAggregateInputType, ... |
| `core-back/generated/prisma/models/SessionRevocation.ts` | SessionRevocationCountAggregateOutputType, GetSessionRevocationAggregateType, SessionRevocationCreateManyAndReturnArgs, AggregateSessionRevocation, Prisma__SessionRevocationClient, ... |
| `core-back/generated/prisma/models/StatementSource.ts` | GetStatementSourceAggregateType, StatementSourceSumAggregateOutputType, StatementSourceMaxAggregateInputType, StatementSourceDeleteManyArgs, Prisma__StatementSourceClient, ... |
| `core-back/generated/prisma/models/StatusRule.ts` | StatusRuleOrderByRelationAggregateInput, StatusRuleIncludeUpdateManyAndReturn, StatusRuleCreateManyAndReturnArgs, StatusRuleSumAggregateInputType, StatusRuleAvgAggregateOutputType, ... |
| `core-back/generated/prisma/models/StepOutput.ts` | StepOutputMaxAggregateOutputType, StepOutputCountOrderByAggregateInput, StepOutputCountAggregateInputType, StepOutputGroupByOutputType, StepOutputSelectCreateManyAndReturn, ... |
| `core-back/generated/prisma/models/StepParameter.ts` | StepParameterMaxAggregateInputType, StepParameterDefaultArgs, StepParameterFindFirstOrThrowArgs, StepParameterModel, StepParameterCreateArgs, ... |
| `core-back/generated/prisma/models/StorageObject.ts` | StorageObjectOrderByWithRelationInput, StorageObject$merchantReportAssetBundlesArgs, StorageObject$regReportOutputsArgs, StorageObjectAggregateArgs, StorageObjectOrderByWithAggregationInput, ... |
| `core-back/generated/prisma/models/StorageObjectAccessLog.ts` | StorageObjectAccessLogCountAggregateOutputType, StorageObjectAccessLogIncludeCreateManyAndReturn, StorageObjectAccessLogMinOrderByAggregateInput, StorageObjectAccessLogFieldRefs, GetStorageObjectAccessLogAggregateType, ... |
| `core-back/generated/prisma/models/StorageObjectLock.ts` | StorageObjectLockCountAggregateOutputType, AggregateStorageObjectLock, StorageObjectLockCreateManyAndReturnArgs, StorageObjectLockCountAggregateInputType, StorageObjectLockCountArgs, ... |
| `core-back/generated/prisma/models/SystemExecutionPlane.ts` | SystemExecutionPlaneGetPayload, SystemExecutionPlaneUncheckedCreateInput, SystemExecutionPlaneMaxAggregateInputType, SystemExecutionPlaneAggregateArgs, SystemExecutionPlaneMinOrderByAggregateInput, ... |
| `core-back/generated/prisma/models/User.ts` | UserMinOrderByAggregateInput, UserMaxAggregateOutputType, UserFindFirstArgs, UserMaxOrderByAggregateInput, User$amlScreeningDispositionsArgs, ... |
| `core-back/generated/prisma/models/UserIdentity.ts` | UserIdentityCountArgs, UserIdentityCountAggregateInputType, UserIdentityCreateManyInput, UserIdentityCreateManyArgs, UserIdentityModel, ... |
| `core-back/generated/prisma/models/VelocityRule.ts` | VelocityRuleSumAggregateOutputType, VelocityRuleCountOrderByAggregateInput, VelocityRuleCreateManyInput, VelocityRuleCountAggregateOutputType, VelocityRule$approvalRequestArgs, ... |
| `core-back/generated/prisma/models/Wallet.ts` | WalletFieldRefs, WalletFindUniqueOrThrowArgs, WalletMinOrderByAggregateInput, WalletCountAggregateOutputType, WalletMinAggregateOutputType, ... |
| `core-back/generated/prisma/models/WidgetDefinition.ts` | WidgetDefinitionGroupByArgs, WidgetDefinitionModel, WidgetDefinitionFindManyArgs, Prisma__WidgetDefinitionClient, WidgetDefinitionIncludeCreateManyAndReturn, ... |
| `core-back/generated/prisma/models/WorkerCursor.ts` | WorkerCursorAggregateArgs, WorkerCursorSelect, WorkerCursorUncheckedCreateInput, WorkerCursorGroupByOutputType, WorkerCursorFindFirstArgs, ... |
| `core-back/test/academy-progress.test.ts` | base, withServer, n, T |
| `merchant-front/src/forms/FiltersContainer/index.tsx` | FilterField |
| `merchant-front/src/utils/common/index.ts` | JsonObject, JsonArray |

## Connected Communities

- **engine/academy +1 dirs · parseStoredProgress** (2 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-2419")
explore(operation:"context", task:"understand prisma/models +10 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
