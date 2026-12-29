--
-- PostgreSQL database dump
--

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: public; Type: SCHEMA; Schema: -; Owner: -
--

CREATE SCHEMA public;

--
-- Name: SCHEMA public; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON SCHEMA public IS 'standard public schema';

--
-- Name: AcademyCertificateStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AcademyCertificateStatus" AS ENUM (
    'ACTIVE',
    'SUPERSEDED',
    'REVOKED'
);

--
-- Name: AdjustmentState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AdjustmentState" AS ENUM (
    'DRAFT',
    'PENDING_REVIEW',
    'APPROVED',
    'EXECUTING',
    'EXECUTED',
    'REJECTED'
);

--
-- Name: AdjustmentType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AdjustmentType" AS ENUM (
    'CHARGEBACK',
    'REFUND',
    'MANUAL_CREDIT',
    'MANUAL_DEBIT',
    'CORRECTION',
    'CASHOUT_SUBTRACTION',
    'WALLET_RECLASSIFICATION'
);

--
-- Name: AmlBaseSeverity; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlBaseSeverity" AS ENUM (
    'LOW',
    'MEDIUM',
    'HIGH',
    'CRITICAL'
);

--
-- Name: AmlCaseStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlCaseStatus" AS ENUM (
    'OPEN',
    'IN_REVIEW',
    'PENDING_CHECKER',
    'RELEASED',
    'REJECTED_VOID',
    'FROZEN',
    'ESCALATED_STR'
);

--
-- Name: AmlMatchDisposition; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlMatchDisposition" AS ENUM (
    'UNREVIEWED',
    'FALSE_POSITIVE',
    'TRUE_MATCH',
    'ESCALATED'
);

--
-- Name: AmlMatchListType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlMatchListType" AS ENUM (
    'SANCTIONS',
    'PEP',
    'ADVERSE_MEDIA',
    'INTERNAL_WATCHLIST'
);

--
-- Name: AmlRuleAction; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlRuleAction" AS ENUM (
    'HOLD',
    'FLAG',
    'BLOCK',
    'CASE_ONLY'
);

--
-- Name: AmlRuleType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlRuleType" AS ENUM (
    'SINGLE_AMOUNT',
    'CUMULATIVE_WINDOW',
    'STRUCTURING',
    'RISK_TIER',
    'COUNTERPARTY_COUNTRY',
    'RAIL',
    'MERCHANT_DIRECT_AMOUNT'
);

--
-- Name: AmlScreeningResult; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlScreeningResult" AS ENUM (
    'CLEAR',
    'POTENTIAL_MATCH',
    'CONFIRMED_MATCH',
    'ERROR'
);

--
-- Name: AmlScreeningSubjectType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlScreeningSubjectType" AS ENUM (
    'MERCHANT',
    'BENEFICIAL_OWNER',
    'END_CLIENT',
    'PAYMENT_ATTEMPT'
);

--
-- Name: AmlScreeningTrigger; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlScreeningTrigger" AS ENUM (
    'ONBOARDING',
    'PERIODIC',
    'LIST_UPDATE',
    'OWNER_CHANGE',
    'TRANSACTION',
    'MANUAL'
);

--
-- Name: AmlSeverity; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlSeverity" AS ENUM (
    'LOW',
    'MEDIUM',
    'HIGH',
    'CRITICAL'
);

--
-- Name: AmlSubjectType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AmlSubjectType" AS ENUM (
    'MERCHANT',
    'END_CLIENT',
    'PAYMENT_ATTEMPT',
    'BENEFICIAL_OWNER'
);

--
-- Name: ApplicationStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ApplicationStatus" AS ENUM (
    'DRAFT',
    'PENDING',
    'ACTIVE',
    'SUSPENDED',
    'CLOSED'
);

--
-- Name: ApprovalMode; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ApprovalMode" AS ENUM (
    'STANDARD',
    'EMERGENCY_RATIFICATION'
);

--
-- Name: ApprovalState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ApprovalState" AS ENUM (
    'DRAFT',
    'PENDING_REVIEW',
    'APPROVED',
    'EXECUTED',
    'REJECTED',
    'EXPIRED'
);

--
-- Name: AssetMime; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AssetMime" AS ENUM (
    'IMAGE_PNG',
    'IMAGE_SVG_XML'
);

--
-- Name: AttemptStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AttemptStatus" AS ENUM (
    'CREATED',
    'INITIATING',
    'AWAITING_CUSTOMER',
    'AUTHORIZING',
    'VERIFYING',
    'UNKNOWN',
    'SUCCEEDED',
    'FAILED',
    'EXPIRED',
    'CANCELLED',
    'BLOCKED',
    'PARTIALLY_REFUNDED',
    'REFUNDED',
    'DISPUTED'
);

--
-- Name: AuthApply; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AuthApply" AS ENUM (
    'HEADER',
    'QUERY',
    'BODY'
);

--
-- Name: AuthMethod; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AuthMethod" AS ENUM (
    'NONE',
    'API_KEY',
    'PERMANENT_TOKEN',
    'TOKEN_ENDPOINT',
    'REFRESH_TOKEN',
    'USERNAME_PASSWORD',
    'BASIC',
    'REQUEST_SIGNATURE',
    'OAUTH2_CLIENT_CREDENTIALS',
    'MUTUAL_TLS'
);

--
-- Name: AvStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."AvStatus" AS ENUM (
    'PENDING',
    'CLEAN',
    'INFECTED'
);

--
-- Name: BackgroundJobState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."BackgroundJobState" AS ENUM (
    'QUEUED',
    'RUNNING',
    'SUCCEEDED',
    'FAILED'
);

--
-- Name: BackgroundJobType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."BackgroundJobType" AS ENUM (
    'RECONCILIATION_RUN',
    'ADJUSTMENT_EXECUTION',
    'REFUND_INQUIRY'
);

--
-- Name: BeneficialOwnerRole; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."BeneficialOwnerRole" AS ENUM (
    'OWNER',
    'DIRECTOR',
    'SIGNATORY',
    'CONTROLLER'
);

--
-- Name: BodyFormat; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."BodyFormat" AS ENUM (
    'JSON',
    'FORM',
    'XML'
);

--
-- Name: CanonicalStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CanonicalStatus" AS ENUM (
    'AWAITING_CUSTOMER',
    'VERIFYING',
    'SUCCEEDED',
    'FAILED',
    'UNKNOWN'
);

--
-- Name: CanonicalizationMode; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CanonicalizationMode" AS ENUM (
    'SORTED_KEY_VALUE_AMP',
    'SORTED_VALUES_HASH',
    'TEMPLATE_STRING',
    'JSON_CANONICAL',
    'RAW_BODY',
    'TIMESTAMP_DOT_RAW_BODY'
);

--
-- Name: CashoutState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CashoutState" AS ENUM (
    'PENDING',
    'REJECTED',
    'PROCESSING',
    'COMPLETE',
    'SUBTRACTED'
);

--
-- Name: ChecksumType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ChecksumType" AS ENUM (
    'NONE',
    'LUHN'
);

--
-- Name: CollectionMode; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CollectionMode" AS ENUM (
    'OTP_PULL',
    'REDIRECT',
    'EMBEDDED',
    'PUSH_APPROVAL',
    'QR_DISPLAY',
    'PAY_CODE',
    'DEEP_LINK',
    'MANUAL',
    'HYBRID'
);

--
-- Name: CommissionCalcType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CommissionCalcType" AS ENUM (
    'FLAT',
    'PERCENTAGE',
    'TIERED',
    'HYBRID'
);

--
-- Name: ConfidentialityClass; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ConfidentialityClass" AS ENUM (
    'PUBLIC',
    'MERCHANT',
    'INTERNAL'
);

--
-- Name: ConfirmationChannelType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ConfirmationChannelType" AS ENUM (
    'WEBHOOK',
    'RETURN_URL',
    'BROWSER_CALLBACK',
    'POLL',
    'STATEMENT',
    'OPERATOR'
);

--
-- Name: ContentType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ContentType" AS ENUM (
    'APPLICATION_JSON',
    'APPLICATION_FORM_URLENCODED',
    'MULTIPART_FORM_DATA',
    'APPLICATION_XML',
    'TEXT_XML',
    'TEXT_PLAIN'
);

--
-- Name: CredentialOwnerType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CredentialOwnerType" AS ENUM (
    'PLATFORM',
    'MERCHANT'
);

--
-- Name: CredentialPolicy; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CredentialPolicy" AS ENUM (
    'PLATFORM',
    'MERCHANT_REQUIRED',
    'MERCHANT_OR_PLATFORM'
);

--
-- Name: CredentialStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CredentialStatus" AS ENUM (
    'UNTESTED',
    'VERIFIED',
    'FAILING',
    'REVOKED'
);

--
-- Name: CryptoAlgorithm; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CryptoAlgorithm" AS ENUM (
    'HMAC_SHA256',
    'HMAC_SHA512',
    'RSA_SHA256',
    'SHA256'
);

--
-- Name: CryptoPurpose; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."CryptoPurpose" AS ENUM (
    'OUTBOUND_SIGN',
    'INBOUND_VERIFY'
);

--
-- Name: DetailChangeSource; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."DetailChangeSource" AS ENUM (
    'PORTAL',
    'ADMIN',
    'API',
    'SYSTEM'
);

--
-- Name: DisputeSource; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."DisputeSource" AS ENUM (
    'WEBHOOK',
    'STATEMENT',
    'MANUAL'
);

--
-- Name: DisputeStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."DisputeStatus" AS ENUM (
    'OPENED',
    'EVIDENCE_REQUESTED',
    'EVIDENCE_SUBMITTED',
    'WON',
    'LOST',
    'EXPIRED',
    'WITHDRAWN'
);

--
-- Name: ErrorClassification; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ErrorClassification" AS ENUM (
    'RETRYABLE_OTP',
    'TERMINAL_DECLINE',
    'LIMIT_EXCEEDED',
    'GATEWAY_FAULT',
    'AMBIGUOUS'
);

--
-- Name: ExternalSubmissionStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ExternalSubmissionStatus" AS ENUM (
    'PENDING',
    'SUBMITTED',
    'FAILED',
    'ACKNOWLEDGED',
    'REJECTED'
);

--
-- Name: FeeBearer; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."FeeBearer" AS ENUM (
    'MERCHANT_ABSORBS',
    'PAYER_SURCHARGE',
    'SPLIT'
);

--
-- Name: FilingAdapterKind; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."FilingAdapterKind" AS ENUM (
    'MANUAL',
    'HTTP'
);

--
-- Name: FilingAdapterStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."FilingAdapterStatus" AS ENUM (
    'ACTIVE',
    'DISABLED'
);

--
-- Name: FlowPhase; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."FlowPhase" AS ENUM (
    'CREDENTIAL_CHECK',
    'PRE_INITIATE',
    'INITIATE',
    'SUBMIT',
    'VERIFY',
    'CANCEL',
    'REFUND',
    'VOID',
    'CAPTURE',
    'SETTLEMENT_FETCH'
);

--
-- Name: FlowStepType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."FlowStepType" AS ENUM (
    'HTTP',
    'COMPUTE',
    'RENDER',
    'WAIT',
    'ASSERT',
    'BRANCH'
);

--
-- Name: GatewayEnvironmentType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayEnvironmentType" AS ENUM (
    'SANDBOX',
    'LIVE'
);

--
-- Name: GatewayInquiryScheduleSource; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayInquiryScheduleSource" AS ENUM (
    'OPERATOR_CASE',
    'AUTOMATIC'
);

--
-- Name: GatewayInquiryScheduleStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayInquiryScheduleStatus" AS ENUM (
    'SCHEDULED',
    'RUNNING',
    'RETRYING',
    'COMPLETED',
    'FAILED',
    'CANCELLED',
    'EXPIRED'
);

--
-- Name: GatewayKind; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayKind" AS ENUM (
    'DIRECT',
    'AGGREGATOR',
    'NATIVE_ADAPTER',
    'INTERNAL'
);

--
-- Name: GatewayRiskClass; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayRiskClass" AS ENUM (
    'NORMAL',
    'HIGH_RISK'
);

--
-- Name: GatewayStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayStatus" AS ENUM (
    'DRAFT',
    'SANDBOX_VERIFIED',
    'PENDING_APPROVAL',
    'LIVE',
    'SUSPENDED',
    'RETIRED'
);

--
-- Name: GatewayVerificationState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayVerificationState" AS ENUM (
    'VERIFIED',
    'UNVERIFIED'
);

--
-- Name: GatewayVersionState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GatewayVersionState" AS ENUM (
    'DRAFT',
    'SANDBOX_VERIFIED',
    'PENDING_APPROVAL',
    'LIVE',
    'SUPERSEDED',
    'ROLLED_BACK'
);

--
-- Name: GlAccountType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."GlAccountType" AS ENUM (
    'TREASURY',
    'GATEWAY_CLEARING',
    'MERCHANT_WALLET',
    'PLATFORM_INCOME',
    'PROVIDER_FEE_EXPENSE',
    'GATEWAY_FEE_EXPENSE',
    'GATEWAY_FEE_ACCRUAL',
    'COMMISSION_RECEIVABLE',
    'AML_HOLD',
    'CHARGEBACK_RESERVE',
    'SUSPENSE'
);

--
-- Name: HealthState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."HealthState" AS ENUM (
    'HEALTHY',
    'DEGRADED',
    'OPEN_BREAKER'
);

--
-- Name: IdentityKind; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IdentityKind" AS ENUM (
    'PHONE',
    'EMAIL',
    'GOOGLE'
);

--
-- Name: IncidentActionStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentActionStatus" AS ENUM (
    'OPEN',
    'IN_PROGRESS',
    'BLOCKED',
    'DONE',
    'CANCELLED'
);

--
-- Name: IncidentCategory; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentCategory" AS ENUM (
    'AVAILABILITY',
    'DATA_INTEGRITY',
    'SECURITY',
    'FRAUD',
    'COMPLIANCE',
    'THIRD_PARTY',
    'PAYMENT_PROCESSING',
    'OTHER'
);

--
-- Name: IncidentCommunicationChannel; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentCommunicationChannel" AS ENUM (
    'STATUS_PAGE',
    'EMAIL',
    'SMS',
    'REGULATOR',
    'INTERNAL'
);

--
-- Name: IncidentImpactScope; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentImpactScope" AS ENUM (
    'PLATFORM',
    'MERCHANT',
    'CHECKOUT',
    'ADMIN',
    'MULTI_TENANT'
);

--
-- Name: IncidentLinkType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentLinkType" AS ENUM (
    'ATTEMPT',
    'MERCHANT',
    'RAIL',
    'GATEWAY',
    'REPORT',
    'CASE',
    'OTHER'
);

--
-- Name: IncidentSeverity; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentSeverity" AS ENUM (
    'SEV1',
    'SEV2',
    'SEV3',
    'SEV4'
);

--
-- Name: IncidentStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentStatus" AS ENUM (
    'DETECTED',
    'TRIAGED',
    'DECLARED',
    'CONTAINED',
    'MONITORING',
    'RESOLVED',
    'POSTMORTEM',
    'CLOSED'
);

--
-- Name: IncidentTimelineType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."IncidentTimelineType" AS ENUM (
    'DETECTED',
    'DECLARED',
    'STATUS_CHANGE',
    'NOTE',
    'ESCALATION',
    'COMMUNICATION',
    'ACTION',
    'REGULATORY'
);

--
-- Name: JoinRequestStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."JoinRequestStatus" AS ENUM (
    'DRAFT',
    'SUBMITTED',
    'IN_REVIEW',
    'INFO_REQUESTED',
    'PENDING_CHECKER',
    'APPROVED',
    'REJECTED',
    'WITHDRAWN',
    'EXPIRED'
);

--
-- Name: JournalDirection; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."JournalDirection" AS ENUM (
    'DEBIT',
    'CREDIT'
);

--
-- Name: JournalRefType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."JournalRefType" AS ENUM (
    'PAYMENT_ATTEMPT',
    'ADJUSTMENT',
    'AML_RELEASE',
    'AML_VOID',
    'SETTLEMENT_SWEEP',
    'FEE_VARIANCE',
    'COMMISSION_NETTING',
    'DISPUTE_OUTCOME'
);

--
-- Name: KybDocumentStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."KybDocumentStatus" AS ENUM (
    'UPLOADED',
    'ACCEPTED',
    'REJECTED',
    'EXPIRED'
);

--
-- Name: KybDocumentType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."KybDocumentType" AS ENUM (
    'COMMERCIAL_REGISTRY',
    'TAX_CERTIFICATE',
    'ARTICLES_OF_ASSOCIATION',
    'OWNER_ID',
    'SIGNATORY_ID',
    'PROOF_OF_ADDRESS',
    'BANK_LETTER',
    'SECTOR_LICENSE',
    'OTHER'
);

--
-- Name: KybRevalidationStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."KybRevalidationStatus" AS ENUM (
    'OPEN',
    'FULFILLED',
    'CANCELLED',
    'EXPIRED'
);

--
-- Name: KybStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."KybStatus" AS ENUM (
    'UNVERIFIED',
    'PENDING',
    'VERIFIED',
    'REJECTED'
);

--
-- Name: KybSubjectType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."KybSubjectType" AS ENUM (
    'MERCHANT',
    'BENEFICIAL_OWNER'
);

--
-- Name: MerchantStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."MerchantStatus" AS ENUM (
    'PENDING',
    'ACTIVE',
    'SUSPENDED',
    'REJECTED',
    'CLOSED'
);

--
-- Name: NotificationChannel; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."NotificationChannel" AS ENUM (
    'SMS',
    'EMAIL',
    'IN_APP'
);

--
-- Name: NotificationLang; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."NotificationLang" AS ENUM (
    'AR',
    'EN'
);

--
-- Name: NotificationStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."NotificationStatus" AS ENUM (
    'QUEUED',
    'SENT',
    'DELIVERED',
    'FAILED',
    'SUPPRESSED'
);

--
-- Name: OnboardingChannel; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."OnboardingChannel" AS ENUM (
    'SELF_SERVICE',
    'ADMIN_ASSISTED'
);

--
-- Name: OperatorCaseKind; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."OperatorCaseKind" AS ENUM (
    'UNKNOWN',
    'HELD',
    'CONFLICT',
    'MISMATCH',
    'LATE_SUCCESS',
    'MANUAL_REVIEW',
    'UNMATCHED_STATEMENT'
);

--
-- Name: OperatorCasePriority; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."OperatorCasePriority" AS ENUM (
    'P1',
    'P2',
    'P3'
);

--
-- Name: OperatorCaseState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."OperatorCaseState" AS ENUM (
    'OPEN',
    'IN_PROGRESS',
    'PENDING_CHECKER',
    'RESOLVED'
);

--
-- Name: OutputEncoding; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."OutputEncoding" AS ENUM (
    'HEX_LOWER',
    'HEX_UPPER',
    'BASE64'
);

--
-- Name: PaymentLinkState; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."PaymentLinkState" AS ENUM (
    'PENDING',
    'COMPLETED',
    'EXPIRED',
    'CANCELLED'
);

--
-- Name: PosStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."PosStatus" AS ENUM (
    'ACTIVE',
    'INACTIVE',
    'BLOCKED'
);

--
-- Name: ProviderEnvironment; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ProviderEnvironment" AS ENUM (
    'EMULATOR',
    'SANDBOX',
    'PRODUCTION'
);

--
-- Name: ProviderSource; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ProviderSource" AS ENUM (
    'EMULATED_FAKE_RAILS',
    'OFFICIAL_PROVIDER'
);

--
-- Name: RailFieldSensitivity; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RailFieldSensitivity" AS ENUM (
    'NORMAL',
    'SENSITIVE',
    'PAN'
);

--
-- Name: RailFieldType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RailFieldType" AS ENUM (
    'PHONE',
    'NUMBER',
    'STRING',
    'OTP',
    'BIRTH_YEAR',
    'CARD_NUMBER',
    'PAN',
    'WALLET_ID',
    'FROM_LIST'
);

--
-- Name: ReconciliationResult; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReconciliationResult" AS ENUM (
    'MATCHED',
    'AMOUNT_MISMATCH',
    'MISSING_AT_GATEWAY',
    'MISSING_LOCALLY',
    'DUPLICATE'
);

--
-- Name: RedirectMethod; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RedirectMethod" AS ENUM (
    'GET',
    'POST_FORM'
);

--
-- Name: RedirectTarget; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RedirectTarget" AS ENUM (
    'SAME_WINDOW',
    'NEW_TAB',
    'TOP_FRAME'
);

--
-- Name: RegulatoryReportStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RegulatoryReportStatus" AS ENUM (
    'DRAFT',
    'PENDING_CHECKER',
    'APPROVED',
    'SUBMITTED',
    'ACKNOWLEDGED',
    'REJECTED_BY_AUTHORITY'
);

--
-- Name: RegulatorySchemaStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RegulatorySchemaStatus" AS ENUM (
    'DRAFT',
    'PROVISIONAL',
    'PENDING_APPROVAL',
    'CONFIRMED',
    'SUPERSEDED',
    'ARCHIVED'
);

--
-- Name: ReportAudienceScope; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportAudienceScope" AS ENUM (
    'BACKOFFICE_INTERNAL',
    'MERCHANT_FACING',
    'BOTH'
);

--
-- Name: ReportAuthorityMode; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportAuthorityMode" AS ENUM (
    'INFERRED_STRICT',
    'SECURITY_ADMIN_OVERRIDE'
);

--
-- Name: ReportChromeType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportChromeType" AS ENUM (
    'HEADER',
    'FOOTER'
);

--
-- Name: ReportOutputFormat; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportOutputFormat" AS ENUM (
    'XML',
    'XLSX',
    'DOCX'
);

--
-- Name: ReportOutputValidationStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportOutputValidationStatus" AS ENUM (
    'NOT_GENERATED',
    'PROVISIONAL_SCHEMA',
    'VALIDATED',
    'INVALID'
);

--
-- Name: ReportSpecStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportSpecStatus" AS ENUM (
    'DRAFT',
    'VERIFIED',
    'PUBLISHED',
    'ARCHIVED'
);

--
-- Name: ReportingRuleStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportingRuleStatus" AS ENUM (
    'PROVISIONAL',
    'CONFIRMED'
);

--
-- Name: ReportingType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReportingType" AS ENUM (
    'LARGE_TRANSACTION',
    'SUSPICIOUS_ACTIVITY',
    'PERIODIC_RETURN',
    'INCIDENT'
);

--
-- Name: RetryPolicy; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RetryPolicy" AS ENUM (
    'SAFE',
    'SAFE_WITH_COOLDOWN',
    'NEVER'
);

--
-- Name: ReturnMethod; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ReturnMethod" AS ENUM (
    'GET',
    'POST'
);

--
-- Name: RiskTier; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RiskTier" AS ENUM (
    'LOW',
    'STANDARD',
    'HIGH'
);

--
-- Name: RouteHealthEventSource; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RouteHealthEventSource" AS ENUM (
    'TRAFFIC',
    'PROBE',
    'CREDENTIAL',
    'OVERRIDE',
    'EXPIRY',
    'SHADOW',
    'INITIAL',
    'MIGRATION'
);

--
-- Name: RouteHealthProbeMethod; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RouteHealthProbeMethod" AS ENUM (
    'CREDENTIAL_CHECK',
    'BASE_URL',
    'NONE'
);

--
-- Name: RouteHealthProbeStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RouteHealthProbeStatus" AS ENUM (
    'PASSED',
    'FAILED',
    'SKIPPED'
);

--
-- Name: RouteStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RouteStatus" AS ENUM (
    'ACTIVE',
    'PAUSED',
    'DRAINING'
);

--
-- Name: RoutingStrategy; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."RoutingStrategy" AS ENUM (
    'EFFECTIVE_COST',
    'STRICT_PRIORITY',
    'WEIGHTED'
);

--
-- Name: ScreeningStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."ScreeningStatus" AS ENUM (
    'NOT_SCREENED',
    'CLEAR',
    'POTENTIAL_MATCH',
    'CONFIRMED_MATCH'
);

--
-- Name: SecretKeyEncoding; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."SecretKeyEncoding" AS ENUM (
    'UTF8',
    'HEX',
    'BASE64'
);

--
-- Name: SettlementTarget; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."SettlementTarget" AS ENUM (
    'PLATFORM_CLEARING',
    'MERCHANT_DIRECT',
    'PROVIDER_HELD'
);

--
-- Name: SideEffect; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."SideEffect" AS ENUM (
    'READ_ONLY',
    'SENDS_NOTIFICATION',
    'MOVES_MONEY'
);

--
-- Name: StatementSourceType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StatementSourceType" AS ENUM (
    'API',
    'SFTP',
    'UPLOAD'
);

--
-- Name: StatusRuleOp; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StatusRuleOp" AS ENUM (
    'EQUALS',
    'NOT_EQUALS',
    'IN',
    'EXISTS',
    'MATCHES'
);

--
-- Name: StepOutputStoreAs; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StepOutputStoreAs" AS ENUM (
    'STATE',
    'PUBLIC',
    'SETTLED_AMOUNT',
    'PROVIDER_FEE',
    'PROVIDER_REF',
    'NETWORK_REF'
);

--
-- Name: StepParameterPlace; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StepParameterPlace" AS ENUM (
    'HEADERS',
    'QUERY',
    'PATH',
    'BODY',
    'FORM',
    'MULTIPART',
    'XML'
);

--
-- Name: StepParameterSource; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StepParameterSource" AS ENUM (
    'GATEWAY_META',
    'ROUTE_META',
    'CREDENTIAL',
    'ATTEMPT',
    'CUSTOMER_FIELD',
    'STATE',
    'PREVIOUS_RESPONSE',
    'URLS',
    'CLIENT_CONTEXT',
    'CONSTANT',
    'NOW',
    'RANDOM',
    'COMPUTED',
    'CRYPTO_SIGNATURE'
);

--
-- Name: StorageAvScanStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StorageAvScanStatus" AS ENUM (
    'NOT_REQUIRED',
    'PENDING',
    'CLEAN',
    'INFECTED',
    'SCAN_ERROR'
);

--
-- Name: StorageBucketTier; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StorageBucketTier" AS ENUM (
    'HOT',
    'COLD',
    'QUARANTINE'
);

--
-- Name: StorageNamespace; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StorageNamespace" AS ENUM (
    'KYB_DOCUMENTS',
    'RECON_STATEMENTS',
    'REGULATORY_REPORTS',
    'REPORT_STUDIO_ASSETS',
    'MERCHANT_STATEMENTS',
    'DISPUTE_EVIDENCE',
    'AML_CASE_ATTACHMENTS',
    'SYSTEM_BRAND_ASSETS',
    'BACKUP_ARTIFACTS'
);

--
-- Name: StorageObjectStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."StorageObjectStatus" AS ENUM (
    'STAGING',
    'QUARANTINE_PENDING_AV',
    'QUARANTINE_REJECTED',
    'ACTIVE',
    'PURGED'
);

--
-- Name: UserRole; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."UserRole" AS ENUM (
    'GATEWAY_ADMIN',
    'SECURITY_ADMIN',
    'FINANCE',
    'OPERATOR',
    'COMPLIANCE',
    'MLRO',
    'SUPPORT',
    'MERCHANT_ADMIN',
    'MERCHANT_STAFF',
    'MERCHANT_CASHIER'
);

--
-- Name: UserStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."UserStatus" AS ENUM (
    'INVITED',
    'ACTIVE',
    'SUSPENDED',
    'DISABLED'
);

--
-- Name: VelocityAction; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."VelocityAction" AS ENUM (
    'REJECT',
    'FLAG'
);

--
-- Name: VelocityScopeType; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."VelocityScopeType" AS ENUM (
    'END_CLIENT_IP',
    'END_CLIENT_PHONE',
    'END_CLIENT_CARD',
    'MERCHANT',
    'APPLICATION',
    'RAIL',
    'LINK'
);

--
-- Name: VerifyMethod; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."VerifyMethod" AS ENUM (
    'HMAC_BODY',
    'HASH_FIELDS',
    'SORTED_VALUES_HASH',
    'RSA',
    'SHARED_TOKEN',
    'IP_ONLY',
    'NONE_PLUS_INQUIRY'
);

--
-- Name: WalletStatus; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."WalletStatus" AS ENUM (
    'PENDING',
    'ACTIVE',
    'FROZEN',
    'CLOSED'
);

--
-- Name: WidgetKind; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public."WidgetKind" AS ENUM (
    'LIGHTBOX',
    'IFRAME',
    'SDK_WEBVIEW',
    'NATIVE_ANDROID'
);

--
-- Name: approval_requests_checker_not_maker(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.approval_requests_checker_not_maker() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW."checker_user_id" IS NOT NULL AND NEW."checker_user_id" = NEW."maker_user_id" THEN
    RAISE EXCEPTION 'checker_user_id must differ from maker_user_id';
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: audit_chain_anchors_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.audit_chain_anchors_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  RAISE EXCEPTION 'audit_chain_anchors is append-only' USING ERRCODE = 'P0001';
END;
$$;

--
-- Name: enforce_execution_plane_env_fence(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_execution_plane_env_fence() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  IF TG_OP = 'UPDATE' AND NEW."env" IS NOT DISTINCT FROM OLD."env" THEN
    RETURN NEW;
  END IF;
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  IF NEW."env"::text <> v_plane THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: Cannot write row with env=% into % database plane (table=%)',
      NEW."env", v_plane, TG_TABLE_NAME
      USING ERRCODE = 'P0001';
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: enforce_provider_child_policy(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_provider_child_policy() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
  v_source "ProviderSource";
  v_environment "ProviderEnvironment";
  v_gateway_id UUID;
  v_version_id UUID;
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;

  IF TG_TABLE_NAME = 'gateway_environments' THEN
    IF NEW."env"::text <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: gateway_environments.env=% must equal database plane %', NEW."env", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    SELECT v."gateway_id" INTO v_gateway_id FROM "gateway_versions" v WHERE v."id" = NEW."gateway_version_id";
  ELSIF TG_TABLE_NAME = 'gateway_auth' THEN
    IF NEW."env" <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: gateway_auth.env=% must equal database plane %', NEW."env", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    SELECT v."gateway_id" INTO v_gateway_id FROM "gateway_versions" v WHERE v."id" = NEW."gateway_version_id";
  ELSIF TG_TABLE_NAME = 'credential_sets' THEN
    IF NEW."env"::text <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: credential_sets.env=% must equal database plane %', NEW."env", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    v_gateway_id := NEW."gateway_id";
  ELSIF TG_TABLE_NAME = 'confirmation_channels' THEN
    IF NEW."execution_plane" IS NULL THEN
      NEW."execution_plane" := v_plane::"GatewayEnvironmentType";
    ELSIF NEW."execution_plane"::text <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: confirmation_channels.execution_plane=% must equal database plane %', NEW."execution_plane", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    SELECT v."gateway_id" INTO v_gateway_id FROM "gateway_versions" v WHERE v."id" = NEW."gateway_version_id";
  ELSIF TG_TABLE_NAME = 'rail_routes' THEN
    v_gateway_id := NEW."gateway_id";
  END IF;

  IF v_gateway_id IS NOT NULL THEN
    SELECT g."provider_source", g."provider_environment" INTO v_source, v_environment
      FROM "gateways" g WHERE g."id" = v_gateway_id;
    IF TG_TABLE_NAME = 'rail_routes' THEN
      IF NEW."provider_source" IS NULL THEN NEW."provider_source" := v_source; END IF;
      IF NEW."provider_environment" IS NULL THEN NEW."provider_environment" := v_environment; END IF;
      IF NEW."provider_source" IS DISTINCT FROM v_source OR NEW."provider_environment" IS DISTINCT FROM v_environment THEN
        RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: rail route classification %/% must match its gateway %/%',
          NEW."provider_source", NEW."provider_environment", v_source, v_environment
          USING ERRCODE = 'P0001';
      END IF;
    END IF;
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: enforce_provider_identity_gateways(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_provider_identity_gateways() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
  v_allow_fake BOOLEAN;
  v_allow_official_sandbox BOOLEAN;
BEGIN
  SELECT "plane", "allow_fake_rails", "allow_official_sandbox_on_live"
    INTO v_plane, v_allow_fake, v_allow_official_sandbox
    FROM "system_execution_plane"
   WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;

  IF TG_OP = 'INSERT' THEN
    IF NEW."provider_family" IS NULL OR btrim(NEW."provider_family") = '' THEN
      NEW."provider_family" := NEW."code";
    END IF;
    IF NEW."provider_source" IS NULL AND NEW."provider_environment" IS NULL THEN
      IF v_plane = 'SANDBOX' THEN
        NEW."provider_source" := 'EMULATED_FAKE_RAILS'::"ProviderSource";
        NEW."provider_environment" := 'EMULATOR'::"ProviderEnvironment";
      ELSE
        NEW."provider_source" := 'OFFICIAL_PROVIDER'::"ProviderSource";
        NEW."provider_environment" := 'PRODUCTION'::"ProviderEnvironment";
      END IF;
    ELSIF NEW."provider_source" IS NULL THEN
      NEW."provider_source" := CASE
        WHEN NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment" THEN 'EMULATED_FAKE_RAILS'::"ProviderSource"
        ELSE 'OFFICIAL_PROVIDER'::"ProviderSource" END;
    ELSIF NEW."provider_environment" IS NULL THEN
      NEW."provider_environment" := CASE
        WHEN NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" THEN 'EMULATOR'::"ProviderEnvironment"
        WHEN v_plane = 'SANDBOX' THEN 'SANDBOX'::"ProviderEnvironment"
        ELSE 'PRODUCTION'::"ProviderEnvironment" END;
    END IF;
    IF NEW."provenance" IS NULL OR btrim(NEW."provenance") = '' THEN
      NEW."provenance" := 'SEED';
    END IF;
  ELSE
    -- Classification is immutable. A new source/environment requires a new integration row.
    IF OLD."provider_source" IS DISTINCT FROM NEW."provider_source"
       OR OLD."provider_environment" IS DISTINCT FROM NEW."provider_environment"
       OR OLD."provider_family" IS DISTINCT FROM NEW."provider_family" THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: provider classification on gateway % is immutable; create a new integration instead', OLD."id"
        USING ERRCODE = 'P0001';
    END IF;
    NEW."provenance" := COALESCE(NEW."provenance", OLD."provenance");
    NEW."contract_version" := COALESCE(NEW."contract_version", OLD."contract_version");
    NEW."contract_hash" := COALESCE(NEW."contract_hash", OLD."contract_hash");
  END IF;

  IF NOT (
    (NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment")
    OR (NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND NEW."provider_environment" IN ('SANDBOX'::"ProviderEnvironment", 'PRODUCTION'::"ProviderEnvironment"))
  ) THEN
    RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: illegal provider classification %/% for gateway %',
      NEW."provider_source", NEW."provider_environment", NEW."code"
      USING ERRCODE = 'P0001';
  END IF;

  IF v_plane = 'SANDBOX' THEN
    IF NOT (
      (NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment")
      OR (NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND NEW."provider_environment" = 'SANDBOX'::"ProviderEnvironment")
    ) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: provider class %/% is forbidden in the Sandbox execution plane',
        NEW."provider_source", NEW."provider_environment"
        USING ERRCODE = 'P0001';
    END IF;
  ELSE
    IF NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource"
       AND NOT COALESCE(v_allow_fake, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: emulated Fake Rails providers require an explicitly attested testing-server Live plane'
        USING ERRCODE = 'P0001';
    END IF;
    IF NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource"
       AND NEW."provider_environment" = 'SANDBOX'::"ProviderEnvironment"
       AND NOT COALESCE(v_allow_official_sandbox, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: official provider sandbox APIs on the Live plane require allow_official_sandbox_on_live (testing server only)'
        USING ERRCODE = 'P0001';
    END IF;
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: enforce_storage_access_log_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_storage_access_log_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  RAISE EXCEPTION 'STORAGE_ACCESS_LOG_APPEND_ONLY: storage_object_access_logs rows cannot be changed or deleted'
    USING ERRCODE = '23503';
END;
$$;

--
-- Name: enforce_storage_lock_invariants(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_storage_lock_invariants() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'STORAGE_LOCK_DELETE_FORBIDDEN: storage_object_locks is append-only (lock_id=%). Set released_at instead.', OLD.id
      USING ERRCODE = '23503';
  END IF;

  IF TG_OP = 'UPDATE' THEN
    IF NEW.id != OLD.id
       OR NEW.object_id != OLD.object_id
       OR NEW.holder_type != OLD.holder_type
       OR NEW.holder_id != OLD.holder_id THEN
      RAISE EXCEPTION 'STORAGE_LOCK_IMMUTABLE_IDENTITY: cannot alter lock identity columns on lock_id=%', OLD.id
        USING ERRCODE = '23514';
    END IF;
  END IF;

  RETURN NEW;
END;
$$;

--
-- Name: enforce_storage_object_invariants(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_storage_object_invariants() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_active_locks INTEGER;
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_DELETE_FORBIDDEN: storage_objects rows cannot be deleted (object_id=%). Transition to PURGED instead.', OLD.id
      USING ERRCODE = '23503';
  END IF;

  IF NEW.id != OLD.id
     OR NEW.namespace != OLD.namespace
     OR NEW.storage_key != OLD.storage_key
     OR NEW.sha256_hex != OLD.sha256_hex
     OR NEW.byte_size != OLD.byte_size
     OR NEW.chunk_size_bytes != OLD.chunk_size_bytes
     OR NEW.chunk_count != OLD.chunk_count
     OR NEW.stream_nonce_prefix != OLD.stream_nonce_prefix
     OR NEW.owner_merchant_id IS DISTINCT FROM OLD.owner_merchant_id
     OR NEW.uploaded_by_actor_type != OLD.uploaded_by_actor_type
     OR NEW.uploaded_by_actor_id != OLD.uploaded_by_actor_id
     OR NEW.required_authority != OLD.required_authority
     OR NEW.confidentiality_tier != OLD.confidentiality_tier
     OR NEW.detected_mime_type != OLD.detected_mime_type
     OR NEW.execution_plane IS DISTINCT FROM OLD.execution_plane THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_IMMUTABLE_FIELD: cannot mutate identity, authority, tenant or plane context of object_id=%', OLD.id
      USING ERRCODE = '23514';
  END IF;

  IF OLD.retain_until IS NOT NULL AND (NEW.retain_until IS NULL OR NEW.retain_until < OLD.retain_until) THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_RETENTION_SHORTEN_FORBIDDEN: cannot shorten retain_until from % to % on object_id=%',
      OLD.retain_until, NEW.retain_until, OLD.id
      USING ERRCODE = '23514';
  END IF;

  IF NEW.status IS DISTINCT FROM OLD.status THEN
    IF NOT (
      (OLD.status = 'STAGING' AND NEW.status IN ('QUARANTINE_PENDING_AV', 'QUARANTINE_REJECTED', 'ACTIVE', 'PURGED'))
      OR (OLD.status = 'QUARANTINE_PENDING_AV' AND NEW.status IN ('ACTIVE', 'QUARANTINE_REJECTED', 'PURGED'))
      OR (OLD.status = 'QUARANTINE_REJECTED' AND NEW.status = 'PURGED')
      OR (OLD.status = 'ACTIVE' AND NEW.status IN ('QUARANTINE_REJECTED', 'PURGED'))
    ) THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_STATUS_TRANSITION_FORBIDDEN: object_id=% cannot move from % to %',
        OLD.id, OLD.status, NEW.status
        USING ERRCODE = '23514';
    END IF;
  END IF;

  -- A claim is the only path that may move a blob. It is taken while the row
  -- is still readable and is cleared if the filesystem move fails.
  IF NEW.gc_claim_token IS NOT NULL
     AND (OLD.gc_claim_token IS NULL OR NEW.gc_claim_token <> OLD.gc_claim_token) THEN
    IF NEW.status NOT IN ('STAGING', 'QUARANTINE_PENDING_AV', 'QUARANTINE_REJECTED', 'ACTIVE') THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_GC_CLAIM_FORBIDDEN: object_id=% is in status %', OLD.id, NEW.status
        USING ERRCODE = '23514';
    END IF;
    IF NEW.legal_hold = TRUE OR OLD.legal_hold = TRUE THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LEGAL_HOLD_ACTIVE: cannot claim held object_id=%', OLD.id
        USING ERRCODE = '23503';
    END IF;
    SELECT COUNT(*) INTO v_active_locks
      FROM "storage_object_locks"
     WHERE "object_id" = OLD.id
       AND "released_at" IS NULL;
    IF v_active_locks > 0 THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LOCKED: cannot claim object_id=% while % active lock(s) exist',
        OLD.id, v_active_locks
        USING ERRCODE = '23503';
    END IF;
    IF OLD.execution_plane <> 'SANDBOX' AND OLD.retain_until IS NOT NULL AND OLD.retain_until > NOW() THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_RETENTION_ACTIVE: cannot claim object_id=% before retain_until=%',
        OLD.id, OLD.retain_until
        USING ERRCODE = '23503';
    END IF;
  END IF;

  IF NEW.status = 'PURGED' AND OLD.status IS DISTINCT FROM 'PURGED' THEN
    IF NEW.legal_hold = TRUE OR OLD.legal_hold = TRUE THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LEGAL_HOLD_ACTIVE: cannot purge held object_id=%', OLD.id
        USING ERRCODE = '23503';
    END IF;
    SELECT COUNT(*) INTO v_active_locks
      FROM "storage_object_locks"
     WHERE "object_id" = OLD.id
       AND "released_at" IS NULL;
    IF v_active_locks > 0 THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LOCKED: cannot transition object_id=% to PURGED while % active lock(s) exist',
        OLD.id, v_active_locks
        USING ERRCODE = '23503';
    END IF;
    IF OLD.execution_plane <> 'SANDBOX' AND OLD.retain_until IS NOT NULL AND OLD.retain_until > NOW() THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_RETENTION_ACTIVE: cannot purge object_id=% before retain_until=%',
        OLD.id, OLD.retain_until
        USING ERRCODE = '23503';
    END IF;
    IF OLD.gc_claim_token IS NULL
       OR (NEW.gc_claim_token IS NOT NULL AND NEW.gc_claim_token <> OLD.gc_claim_token) THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_GC_CLAIM_REQUIRED: object_id=% must be claimed before it is purged', OLD.id
        USING ERRCODE = '23514';
    END IF;
  END IF;

  IF NEW.status = 'QUARANTINE_REJECTED' AND OLD.status != NEW.status THEN
    IF NEW.legal_hold = TRUE OR OLD.legal_hold = TRUE THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LEGAL_HOLD_ACTIVE: cannot reject held object_id=%', OLD.id
        USING ERRCODE = '23503';
    END IF;
    SELECT COUNT(*) INTO v_active_locks
      FROM "storage_object_locks"
     WHERE "object_id" = OLD.id
       AND "released_at" IS NULL;
    IF v_active_locks > 0 THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LOCKED: cannot reject object_id=% while % active lock(s) exist',
        OLD.id, v_active_locks
        USING ERRCODE = '23503';
    END IF;
  END IF;

  RETURN NEW;
END;
$$;

--
-- Name: ensure_journal_line_partitions(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.ensure_journal_line_partitions(months_ahead integer DEFAULT 18) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    SET lock_timeout TO '5s'
    SET "TimeZone" TO 'UTC'
    AS $$
DECLARE
  v_offset INT;
  start_date DATE;
  end_date DATE;
  suffix TEXT;
  part_name TEXT;
BEGIN
  -- The application role may call this function from JournalPartitionWorker; keep the bound so a
  -- compromised caller cannot create thousands of tables (AUTO-01).
  IF months_ahead IS NULL OR months_ahead < 1 OR months_ahead > 60 THEN
    RAISE EXCEPTION 'ensure_journal_line_partitions: months_ahead must be between 1 and 60 (got %)', months_ahead
      USING ERRCODE = '22023';
  END IF;
  FOR v_offset IN 0..months_ahead - 1 LOOP
    start_date := (date_trunc('month', now())::date + (v_offset || ' months')::interval)::date;
    end_date := (start_date + interval '1 month')::date;
    suffix := to_char(start_date, 'YYYY_MM');
    part_name := format('journal_lines_%s', suffix);

    IF to_regclass(format('%I', part_name)) IS NULL THEN
      BEGIN
        EXECUTE format(
          'CREATE TABLE %I PARTITION OF "journal_lines" FOR VALUES FROM (%L) TO (%L)',
          part_name, start_date, end_date
        );
        -- Storage parameters only on a partition THIS call creates: the 6-hourly run never takes
        -- a SHARE UPDATE EXCLUSIVE lock on an existing (possibly hot) partition.
        EXECUTE format(
          'ALTER TABLE %I SET (fillfactor = 100, autovacuum_vacuum_insert_scale_factor = 0.01, autovacuum_vacuum_insert_threshold = 1000, autovacuum_analyze_scale_factor = 0.02)',
          part_name
        );
      EXCEPTION
        WHEN duplicate_table OR unique_violation THEN
          -- Another caller created this month between the check and the CREATE (it also sets the
          -- storage parameters). Nothing to do but the guard below.
          NULL;
        WHEN check_violation THEN
          -- journal_lines_default already holds rows of this month: creating the partition would
          -- have to move them. The rows stay correct where they are; an operator moves them.
          RAISE WARNING 'ensure_journal_line_partitions: % not created, journal_lines_default holds rows in [%, %); move them out of the default partition first',
            part_name, start_date, end_date;
          CONTINUE;
        WHEN lock_not_available THEN
          RAISE WARNING 'ensure_journal_line_partitions: % not created, lock wait timed out; the next run retries', part_name;
          CONTINUE;
      END;
    END IF;

    BEGIN
      PERFORM pgw_guard_journal_line_partition(format('%I', part_name)::regclass);
    EXCEPTION
      WHEN duplicate_object THEN
        NULL; -- a concurrent caller installed the truncate guard first
    END;
  END LOOP;
END;
$$;

--
-- Name: guard_storage_access_log_plane(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_storage_access_log_plane() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
  v_object_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  SELECT "execution_plane" INTO v_object_plane FROM "storage_objects" WHERE "id" = NEW."object_id";
  IF v_object_plane IS NULL THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_NOT_FOUND: storage_object_access_logs object_id=% does not exist', NEW."object_id"
      USING ERRCODE = '23503';
  END IF;
  IF NEW."execution_plane" IS NULL OR btrim(NEW."execution_plane") = '' THEN
    NEW."execution_plane" := v_object_plane;
  END IF;
  IF NEW."execution_plane" <> v_plane OR NEW."execution_plane" <> v_object_plane THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_object_access_logs.execution_plane=% must equal database/object plane %/%',
      NEW."execution_plane", v_plane, v_object_plane
      USING ERRCODE = 'P0001';
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: guard_storage_lock_plane(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_storage_lock_plane() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
  v_object_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  SELECT "execution_plane" INTO v_object_plane FROM "storage_objects" WHERE "id" = NEW."object_id";
  IF v_object_plane IS NULL THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_NOT_FOUND: storage_object_locks object_id=% does not exist', NEW."object_id"
      USING ERRCODE = '23503';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW."execution_plane" IS NULL OR btrim(NEW."execution_plane") = '' THEN
      NEW."execution_plane" := v_object_plane;
    END IF;
    IF NEW."execution_plane" <> v_plane OR NEW."execution_plane" <> v_object_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_object_locks.execution_plane=% must equal database/object plane %/%',
        NEW."execution_plane", v_plane, v_object_plane
        USING ERRCODE = 'P0001';
    END IF;
  ELSIF NEW."execution_plane" IS DISTINCT FROM OLD."execution_plane" THEN
    RAISE EXCEPTION 'STORAGE_LOCK_IMMUTABLE_IDENTITY: cannot change execution_plane of lock_id=%', OLD."id"
      USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: guard_storage_object_plane(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_storage_object_plane() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW."execution_plane" IS NULL OR btrim(NEW."execution_plane") = '' THEN
      NEW."execution_plane" := v_plane;
    END IF;
    IF NEW."execution_plane" <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_objects.execution_plane=% must equal database plane %',
        NEW."execution_plane", v_plane
        USING ERRCODE = 'P0001';
    END IF;
  ELSIF NEW."execution_plane" IS DISTINCT FROM OLD."execution_plane" THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_IMMUTABLE_FIELD: cannot change execution_plane of object_id=%', OLD."id"
      USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: guard_system_execution_plane(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_system_execution_plane() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_owner OID;
BEGIN
  SELECT c.relowner INTO v_owner
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE n.nspname = 'public' AND c.relname = 'system_execution_plane';
  IF NOT COALESCE(pg_has_role(current_user, v_owner, 'MEMBER'), FALSE) THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane is owner-maintained; runtime role % cannot modify execution-plane policy', current_user
      USING ERRCODE = 'P0001';
  END IF;
  RETURN COALESCE(NEW, OLD);
END;
$$;

--
-- Name: pgw_append_only_maintenance_allowed(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_append_only_maintenance_allowed() RETURNS boolean
    LANGUAGE sql STABLE
    AS $$
  SELECT COALESCE(current_setting('pgw.append_only_maintenance', true), '') = 'on'
    AND (
      EXISTS (SELECT 1 FROM pg_roles r WHERE r.rolname = session_user AND r.rolsuper)
      OR EXISTS (
        SELECT 1
        FROM pg_roles m
        WHERE m.rolname IN ('pgw_app', 'pgw_migrator')
          AND pg_has_role(session_user, m.oid, 'MEMBER')
      )
    )
$$;

--
-- Name: pgw_append_only_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_append_only_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF pgw_append_only_maintenance_allowed() THEN
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'append-only table %: % is not allowed', TG_TABLE_NAME, TG_OP
    USING ERRCODE = '55000';
END $$;

--
-- Name: pgw_append_only_truncate(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_append_only_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF pgw_append_only_maintenance_allowed() THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'append-only table %: TRUNCATE is not allowed', TG_TABLE_NAME
    USING ERRCODE = '55000';
END $$;

--
-- Name: pgw_archive_attempts(timestamp with time zone, integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_archive_attempts(p_before timestamp with time zone, p_limit integer DEFAULT 1000) RETURNS integer
    LANGUAGE plpgsql SECURITY DEFINER
    AS $$
DECLARE
  v_moved integer := 0;
BEGIN
  WITH candidates AS (
    SELECT id
    FROM "payment_attempts"
    WHERE status::text IN ('SUCCEEDED', 'FAILED', 'CANCELLED', 'EXPIRED', 'BLOCKED')
      AND COALESCE(terminal_at AT TIME ZONE 'UTC', updated_at AT TIME ZONE 'UTC') < p_before
    ORDER BY id
    LIMIT GREATEST(1, LEAST(p_limit, 10000))
    FOR UPDATE SKIP LOCKED
  ),
  moved AS (
    INSERT INTO "payment_attempts_archive" (
      id, merchant_id, application_id, link_id, gateway_id, status,
      currency, requested_amount, total_charged_amount, created_at, terminal_at
    )
    SELECT
      pa.id,
      pa.merchant_id,
      pa.application_id,
      pa.link_id,
      pa.gateway_id,
      pa.status::text,
      pa.currency,
      pa.requested_amount,
      pa.total_charged_amount,
      pa.created_at AT TIME ZONE 'UTC',
      COALESCE(pa.terminal_at AT TIME ZONE 'UTC', pa.updated_at AT TIME ZONE 'UTC')
    FROM "payment_attempts" pa
    JOIN candidates c ON c.id = pa.id
    ON CONFLICT DO NOTHING
    RETURNING id
  )
  SELECT COUNT(*) INTO v_moved FROM moved;

  RETURN v_moved;
END $$;

--
-- Name: pgw_check_journal_entry_balanced(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_check_journal_entry_balanced() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_net numeric;
  v_line_count integer;
  v_seen text;
  v_entry_text text;
  v_month_start timestamp;
BEGIN
  IF COALESCE(current_setting('pgw.enforce_journal_balance', true), 'on') <> 'on' THEN
    RETURN NEW;
  END IF;

  v_entry_text := NEW.entry_id::text;
  v_seen := COALESCE(current_setting('pgw.balanced_entries', true), '');
  IF v_seen <> '' AND position(',' || v_entry_text || ',' IN ',' || v_seen || ',') > 0 THEN
    RETURN NEW;
  END IF;

  v_month_start := date_trunc('month', NEW.created_at);

  SELECT
    COUNT(*),
    COALESCE(SUM(
      CASE
        WHEN direction::text = 'DEBIT' THEN amount
        ELSE -amount
      END
    ), 0)
  INTO v_line_count, v_net
  FROM "journal_lines"
  WHERE entry_id = NEW.entry_id
    AND created_at >= v_month_start
    AND created_at < v_month_start + interval '1 month';

  IF v_line_count < 2 OR v_net <> 0 THEN
    RAISE EXCEPTION 'JOURNAL_ENTRY_UNBALANCED: entry_id=% lines=% net=%',
      NEW.entry_id, v_line_count, v_net
      USING ERRCODE = '23514';
  END IF;

  IF length(v_seen) < 2048 THEN
    PERFORM set_config(
      'pgw.balanced_entries',
      CASE WHEN v_seen = '' THEN v_entry_text ELSE v_seen || ',' || v_entry_text END,
      true
    );
  END IF;

  RETURN NEW;
END $$;

--
-- Name: pgw_gl_account_create_shards(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_gl_account_create_shards() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  INSERT INTO "gl_account_shards" ("gl_account_id", "shard_id")
  SELECT NEW."id", g."shard_id" FROM generate_series(0, NEW."shard_count" - 1) AS g("shard_id")
  ON CONFLICT ("gl_account_id", "shard_id") DO NOTHING;
  RETURN NEW;
END;
$$;

--
-- Name: pgw_guard_journal_line_partition(regclass); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_guard_journal_line_partition(part regclass) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_trigger
    WHERE tgrelid = part AND tgname = 'pgw_journal_lines_no_truncate' AND NOT tgisinternal
  ) THEN
    EXECUTE format(
      'CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON %s FOR EACH STATEMENT EXECUTE FUNCTION pgw_reject_ledger_truncate()',
      part
    );
    -- Privileges of the non-owner application role on a NEW partition. Default privileges only follow the role that
    -- creates an object, and the daily cron creates partitions as the superuser, not as the owner that ran the
    -- migrations: without this the application role could not read or write a partition created after the migration
    -- (the first ledger posting of a new month would fail). It gets what the migrations give it on every other
    -- ledger partition: read and insert, never UPDATE, DELETE or TRUNCATE. Done once per partition (this branch), so
    -- the daily run never takes a lock on a hot partition.
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_app') THEN
      EXECUTE format('GRANT SELECT, INSERT ON %s TO pgw_app', part);
      EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON %s FROM pgw_app', part);
    END IF;
  END IF;
END;
$$;

--
-- Name: pgw_ledger_maintenance_allowed(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_ledger_maintenance_allowed() RETURNS boolean
    LANGUAGE sql STABLE
    AS $$
  SELECT COALESCE(current_setting('pgw.ledger_maintenance', true), '') = 'on'
     AND (
       EXISTS (SELECT 1 FROM pg_roles r WHERE r.rolname = session_user AND r.rolsuper)
       OR EXISTS (
         SELECT 1 FROM pg_roles m
         WHERE m.rolname = 'pgw_ledger_maintenance' AND pg_has_role(session_user, m.oid, 'MEMBER')
       )
     )
$$;

--
-- Name: pgw_normalize_arabic(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_normalize_arabic(input text) RETURNS text
    LANGUAGE sql IMMUTABLE STRICT
    AS $$
  SELECT trim(regexp_replace(
    translate(
      lower(input),
      'أإآىةًٌٍَُِّْ',
      'ااايه'
    ),
    '\s+',
    ' ',
    'g'
  ));
$$;

--
-- Name: pgw_reject_audit_log_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_reject_audit_log_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP = 'DELETE' AND current_user = 'pgw_retention' THEN
    RETURN OLD;
  END IF;
  IF pgw_ledger_maintenance_allowed() THEN
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'append-only table %: % is not allowed', TG_TABLE_NAME, TG_OP
    USING ERRCODE = '55000';
END $$;

--
-- Name: pgw_reject_ledger_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_reject_ledger_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF pgw_ledger_maintenance_allowed() THEN
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'append-only table %: % is not allowed', TG_TABLE_NAME, TG_OP
    USING ERRCODE = '55000';
END $$;

--
-- Name: pgw_reject_ledger_truncate(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_reject_ledger_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF pgw_ledger_maintenance_allowed() THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'append-only table %: TRUNCATE is not allowed', TG_TABLE_NAME
    USING ERRCODE = '55000';
END $$;

--
-- Name: pgw_report_execution_audit_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_report_execution_audit_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    RAISE EXCEPTION 'report_execution_audit is append-only';
END;
$$;

--
-- Name: pgw_retention_purge(regclass, timestamp with time zone, integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_retention_purge(p_table regclass, p_before timestamp with time zone, p_limit integer) RETURNS bigint
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'pg_catalog', 'public'
    SET lock_timeout TO '5s'
    AS $_$
DECLARE
  v_name TEXT;
  v_schema TEXT;
  v_kind "char";
  v_time_column NAME;
  v_batch INT;
  v_deleted BIGINT := 0;
BEGIN
  IF p_before IS NULL THEN
    RAISE EXCEPTION 'RETENTION_CUTOFF_REQUIRED: p_before is required' USING ERRCODE = '22023';
  END IF;
  v_batch := LEAST(GREATEST(COALESCE(p_limit, 1000), 1), 100000);

  SELECT n.nspname, c.relname, c.relkind
    INTO v_schema, v_name, v_kind
    FROM pg_catalog.pg_class c
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
   WHERE c.oid = p_table;

  IF v_name IS NULL OR v_kind <> 'r' OR v_schema <> 'public' THEN
    RAISE EXCEPTION 'RETENTION_TABLE_NOT_ALLOWED: % is not an allowlisted table', p_table
      USING ERRCODE = '42501';
  END IF;

  SELECT a.time_column INTO v_time_column
    FROM public.retention_allowlist a
   WHERE a.table_name = v_name AND a.enabled;
  IF v_time_column IS NULL THEN
    RAISE EXCEPTION 'RETENTION_TABLE_NOT_ALLOWED: % is not in retention_allowlist', v_name
      USING ERRCODE = '42501';
  END IF;

  -- Identifiers come from pg_catalog (a relation name and an attribute name), never from caller
  -- text, and are quoted with %I.
  EXECUTE format(
    'DELETE FROM public.%I
      WHERE ctid IN (SELECT ctid FROM public.%I WHERE %I < $1 ORDER BY %I LIMIT $2)',
    v_name, v_name, v_time_column, v_time_column
  ) USING p_before, v_batch;
  GET DIAGNOSTICS v_deleted = ROW_COUNT;

  INSERT INTO public.retention_runs (table_name, cutoff, requested_limit, deleted, caller, ok)
  VALUES (v_name, p_before, v_batch, v_deleted, session_user, true);

  RETURN v_deleted;
EXCEPTION
  WHEN OTHERS THEN
    INSERT INTO public.retention_runs (table_name, cutoff, requested_limit, deleted, caller, ok, error)
    VALUES (COALESCE(v_name, p_table::text), p_before, v_batch, 0, session_user, false, SQLERRM);
    RAISE;
END;
$_$;

--
-- Name: pgw_sync_attempt_tz(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_sync_attempt_tz() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW."created_at_tz" IS NULL AND NEW."created_at" IS NOT NULL THEN
    NEW."created_at_tz" := NEW."created_at" AT TIME ZONE 'UTC';
  END IF;
  IF NEW."updated_at" IS NOT NULL THEN
    NEW."updated_at_tz" := NEW."updated_at" AT TIME ZONE 'UTC';
  END IF;
  IF NEW."terminal_at" IS NOT NULL THEN
    NEW."terminal_at_tz" := NEW."terminal_at" AT TIME ZONE 'UTC';
  END IF;
  RETURN NEW;
END $$;

--
-- Name: pgw_touch_updated_at(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.pgw_touch_updated_at() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF pg_typeof(NEW."updated_at") = 'timestamp with time zone'::regtype THEN
    NEW."updated_at" := statement_timestamp();
  ELSE
    NEW."updated_at" := statement_timestamp() AT TIME ZONE 'UTC';
  END IF;
  RETURN NEW;
END $$;

--
-- Name: populate_attempt_provider_identity(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.populate_attempt_provider_identity() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_plane VARCHAR(16);
  v_allow_fake BOOLEAN;
  v_allow_official_sandbox BOOLEAN;
  v_source "ProviderSource";
  v_environment "ProviderEnvironment";
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF (OLD."provider_source" IS DISTINCT FROM NEW."provider_source" AND NEW."provider_source" IS NOT NULL)
       OR (OLD."provider_environment" IS DISTINCT FROM NEW."provider_environment" AND NEW."provider_environment" IS NOT NULL) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: attempt provider identity snapshot is immutable'
        USING ERRCODE = 'P0001';
    END IF;
    NEW."provider_source" := OLD."provider_source";
    NEW."provider_environment" := OLD."provider_environment";
    RETURN NEW;
  END IF;
  SELECT "plane", "allow_fake_rails", "allow_official_sandbox_on_live"
    INTO v_plane, v_allow_fake, v_allow_official_sandbox
    FROM "system_execution_plane" WHERE "id" = 1;
  IF NEW."provider_source" IS NULL OR NEW."provider_environment" IS NULL THEN
    SELECT g."provider_source", g."provider_environment" INTO v_source, v_environment
      FROM "gateway_versions" v JOIN "gateways" g ON g."id" = v."gateway_id"
     WHERE v."id" = NEW."gateway_version_id";
    NEW."provider_source" := COALESCE(NEW."provider_source", v_source,
      CASE WHEN v_plane = 'SANDBOX' THEN 'EMULATED_FAKE_RAILS'::"ProviderSource" ELSE 'OFFICIAL_PROVIDER'::"ProviderSource" END);
    NEW."provider_environment" := COALESCE(NEW."provider_environment", v_environment,
      CASE WHEN v_plane = 'SANDBOX' THEN 'EMULATOR'::"ProviderEnvironment" ELSE 'PRODUCTION'::"ProviderEnvironment" END);
  END IF;
  IF NOT (
    (NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment")
    OR (NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND NEW."provider_environment" IN ('SANDBOX'::"ProviderEnvironment", 'PRODUCTION'::"ProviderEnvironment"))
  ) THEN
    RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: illegal provider classification on payment attempt'
      USING ERRCODE = 'P0001';
  END IF;
  IF v_plane = 'SANDBOX' THEN
    IF NEW."provider_source" = 'OFFICIAL_PROVIDER' AND NEW."provider_environment" = 'PRODUCTION' THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: official production provider cannot be snapshotted in Sandbox'
        USING ERRCODE = 'P0001';
    END IF;
  ELSE
    IF NEW."provider_source" = 'EMULATED_FAKE_RAILS' AND NOT COALESCE(v_allow_fake, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: emulated provider cannot be snapshotted on the Live plane without a testing-server attestation'
        USING ERRCODE = 'P0001';
    END IF;
    IF NEW."provider_source" = 'OFFICIAL_PROVIDER' AND NEW."provider_environment" = 'SANDBOX'
       AND NOT COALESCE(v_allow_official_sandbox, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: official sandbox provider cannot be snapshotted on the Live plane without allow_official_sandbox_on_live'
        USING ERRCODE = 'P0001';
    END IF;
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: populate_wire_log_provider_identity(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.populate_wire_log_provider_identity() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW."provider_source" IS NULL OR NEW."provider_environment" IS NULL THEN
    SELECT COALESCE(a."provider_source", g."provider_source"),
           COALESCE(a."provider_environment", g."provider_environment")
      INTO NEW."provider_source", NEW."provider_environment"
      FROM (SELECT 1) AS _one
      LEFT JOIN "payment_attempts" a ON a."id" = NEW."attempt_id"
      LEFT JOIN "gateways" g ON g."id" = NEW."gateway_id";
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: prevent_merchant_report_audit_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.prevent_merchant_report_audit_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    RAISE EXCEPTION 'merchant_report_execution_audit is append-only';
END;
$$;

--
-- Name: regulatory_schema_definition_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.regulatory_schema_definition_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF OLD.status <> 'DRAFT' AND (
    NEW.definition_text IS DISTINCT FROM OLD.definition_text
    OR NEW.mapping_blueprint_json IS DISTINCT FROM OLD.mapping_blueprint_json
    OR NEW.compiled_definition_json IS DISTINCT FROM OLD.compiled_definition_json
    OR NEW.template_ciphertext IS DISTINCT FROM OLD.template_ciphertext
  ) THEN
    RAISE EXCEPTION 'confirmed regulatory schema definitions are immutable' USING ERRCODE = 'P0001';
  END IF;
  RETURN NEW;
END;
$$;

--
-- Name: set_payment_attempt_health_markers(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.set_payment_attempt_health_markers() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW.status::text = 'UNKNOWN' THEN
    NEW.first_unknown_at := COALESCE(NEW.first_unknown_at, now());
  END IF;
  IF NEW.status::text IN ('SUCCEEDED', 'FAILED', 'EXPIRED', 'CANCELLED', 'BLOCKED', 'REFUNDED', 'PARTIALLY_REFUNDED', 'DISPUTED') THEN
    NEW.first_terminal_at := COALESCE(NEW.first_terminal_at, NEW.terminal_at, now());
  END IF;
  IF NEW.canonical_error IS NULL
     AND NEW.substatus IS NOT NULL
     AND NEW.substatus NOT IN ('FINALIZING', 'FAILED', 'INQUIRY_FAILED')
     AND NEW.status::text IN ('FAILED', 'UNKNOWN') THEN
    NEW.canonical_error := NEW.substatus;
  END IF;
  RETURN NEW;
END;
$$;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: _prisma_migrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public._prisma_migrations (
    id character varying(36) NOT NULL,
    checksum character varying(64) NOT NULL,
    finished_at timestamp with time zone,
    migration_name character varying(255) NOT NULL,
    logs text,
    rolled_back_at timestamp with time zone,
    started_at timestamp with time zone DEFAULT now() NOT NULL,
    applied_steps_count integer DEFAULT 0 NOT NULL
);

--
-- Name: academy_certificates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.academy_certificates (
    id uuid NOT NULL,
    public_id character varying(64) NOT NULL,
    display_id character varying(32) NOT NULL,
    user_id uuid NOT NULL,
    track_id character varying(64) NOT NULL,
    badge_code character varying(64) NOT NULL,
    holder_name character varying(120) NOT NULL,
    earned_at timestamp(3) with time zone NOT NULL,
    expires_at timestamp(3) with time zone NOT NULL,
    content_version character varying(20) NOT NULL,
    status public."AcademyCertificateStatus" DEFAULT 'ACTIVE'::public."AcademyCertificateStatus" NOT NULL,
    revoked_at timestamp(3) with time zone,
    revoked_by_user_id uuid,
    revocation_reason character varying(500),
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: access_role_authorities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.access_role_authorities (
    role_id uuid NOT NULL,
    authority_key text NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: access_roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.access_roles (
    id uuid NOT NULL,
    slug text NOT NULL,
    name text NOT NULL,
    description text DEFAULT ''::text NOT NULL,
    governance_track public."UserRole",
    default_is_maker boolean DEFAULT false NOT NULL,
    default_is_checker boolean DEFAULT false NOT NULL,
    is_system boolean DEFAULT false NOT NULL,
    status text DEFAULT 'ACTIVE'::text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    created_by uuid,
    updated_by uuid,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT access_roles_governance_track_staff_check CHECK (((governance_track IS NULL) OR (governance_track = ANY (ARRAY['GATEWAY_ADMIN'::public."UserRole", 'SECURITY_ADMIN'::public."UserRole", 'FINANCE'::public."UserRole", 'OPERATOR'::public."UserRole", 'COMPLIANCE'::public."UserRole", 'MLRO'::public."UserRole", 'SUPPORT'::public."UserRole"])))),
    CONSTRAINT access_roles_slug_format_check CHECK ((slug ~ '^[a-z0-9][a-z0-9_-]{1,63}$'::text)),
    CONSTRAINT access_roles_status_check CHECK ((status = ANY (ARRAY['ACTIVE'::text, 'ARCHIVED'::text])))
);

--
-- Name: access_token_ips; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.access_token_ips (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    token_id uuid NOT NULL,
    cidr text NOT NULL
);

--
-- Name: access_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.access_tokens (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    application_id uuid NOT NULL,
    name text NOT NULL,
    token_hash character(64) NOT NULL,
    last_four character(4) NOT NULL,
    scopes jsonb NOT NULL,
    ip_whitelist_enabled boolean DEFAULT false NOT NULL,
    revoked_at timestamp(3) without time zone,
    last_used_at timestamp(3) without time zone,
    expires_at timestamp(3) without time zone,
    env public."GatewayEnvironmentType" DEFAULT 'LIVE'::public."GatewayEnvironmentType" NOT NULL,
    token_version smallint DEFAULT 1 NOT NULL,
    public_id text,
    secret_hmac text,
    rate_limit_rpm integer,
    last_used_ip text
);

--
-- Name: adjustments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.adjustments (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    type public."AdjustmentType" NOT NULL,
    target_gl_account_id uuid NOT NULL,
    source_attempt_id uuid,
    dispute_id uuid,
    drafted_by_system boolean DEFAULT false NOT NULL,
    amount numeric(18,4) NOT NULL,
    reverse_commission boolean DEFAULT false NOT NULL,
    reason text NOT NULL,
    external_dispute_ref text,
    provider_refund_ref text,
    state public."AdjustmentState" DEFAULT 'DRAFT'::public."AdjustmentState" NOT NULL,
    journal_entry_id uuid,
    provider_operation_state text,
    provider_idempotency_key text,
    client_idempotency_key text,
    client_request_hash text,
    provider_attempted_at timestamp with time zone,
    provider_confirmed_at timestamp with time zone,
    provider_error text,
    provider_response_json jsonb,
    operation_attempts integer DEFAULT 0 NOT NULL,
    next_reconcile_at timestamp with time zone,
    operation_source text,
    source_gl_account_id uuid,
    original_journal_entry_id uuid,
    reverses_adjustment_id uuid,
    finding_id uuid,
    CONSTRAINT adjustments_operation_attempts_check CHECK ((operation_attempts >= 0)),
    CONSTRAINT adjustments_provider_operation_state_check CHECK (((provider_operation_state IS NULL) OR (provider_operation_state = ANY (ARRAY['RESERVED'::text, 'DISPATCHING'::text, 'PROVIDER_CONFIRMED'::text, 'PROVIDER_REJECTED'::text, 'AMBIGUOUS'::text, 'RECONCILIATION_REQUIRED'::text, 'FINALIZED'::text, 'FAILED'::text]))))
);

--
-- Name: aml_case_evidence; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.aml_case_evidence (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    aml_case_id uuid NOT NULL,
    storage_object_id uuid NOT NULL,
    evidence_type character varying(64) NOT NULL,
    notes text,
    uploaded_by_id character varying(128) NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: aml_cases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.aml_cases (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    subject_type public."AmlSubjectType" NOT NULL,
    subject_id text NOT NULL,
    trigger_reason text NOT NULL,
    severity public."AmlSeverity" NOT NULL,
    severity_inputs_json jsonb NOT NULL,
    screening_id uuid,
    rule_id uuid,
    rule_version integer,
    hold_journal_entry_id uuid,
    status public."AmlCaseStatus" DEFAULT 'OPEN'::public."AmlCaseStatus" NOT NULL,
    sla_due_at timestamp(3) without time zone,
    assigned_reviewer_id uuid,
    regulatory_report_id text,
    confidential boolean DEFAULT true NOT NULL,
    reviewer_notes text
);

--
-- Name: aml_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.aml_policies (
    rule_code text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    active boolean DEFAULT true NOT NULL,
    config_json jsonb NOT NULL,
    updated_by uuid,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: aml_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.aml_rules (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    rule_type public."AmlRuleType" NOT NULL,
    scope jsonb NOT NULL,
    params jsonb NOT NULL,
    action public."AmlRuleAction" NOT NULL,
    base_severity public."AmlBaseSeverity" NOT NULL,
    active boolean DEFAULT true NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    effective_from timestamp(3) without time zone NOT NULL,
    effective_to timestamp(3) without time zone,
    approval_request_id uuid
);

--
-- Name: aml_screening_matches; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.aml_screening_matches (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    screening_id uuid NOT NULL,
    list_type public."AmlMatchListType" NOT NULL,
    list_name text NOT NULL,
    list_entry_ref text NOT NULL,
    matched_name text NOT NULL,
    score numeric(5,2) NOT NULL,
    attributes_json jsonb NOT NULL,
    disposition public."AmlMatchDisposition" DEFAULT 'UNREVIEWED'::public."AmlMatchDisposition" NOT NULL,
    disposition_by uuid,
    disposition_notes text,
    suppress_future boolean DEFAULT false NOT NULL,
    suppress_until date
);

--
-- Name: aml_screenings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.aml_screenings (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    subject_type public."AmlScreeningSubjectType" NOT NULL,
    subject_id text NOT NULL,
    trigger public."AmlScreeningTrigger" NOT NULL,
    provider_code text NOT NULL,
    provider_request_ref text,
    list_versions_json jsonb NOT NULL,
    input_hash character(64) NOT NULL,
    result public."AmlScreeningResult" NOT NULL,
    match_count integer DEFAULT 0 NOT NULL,
    highest_score numeric(5,2),
    requested_at timestamp(3) without time zone NOT NULL,
    completed_at timestamp(3) without time zone
);

--
-- Name: applications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.applications (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    name text NOT NULL,
    business_use_description text,
    expected_monthly_volume numeric(18,4) DEFAULT 0 NOT NULL,
    assigned_wallet_id uuid NOT NULL,
    rail_whitelist jsonb,
    redirect_domain_allowlist jsonb,
    status public."ApplicationStatus" DEFAULT 'PENDING'::public."ApplicationStatus" NOT NULL
);

--
-- Name: approval_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.approval_policies (
    subject_type text NOT NULL,
    required_approvals integer DEFAULT 1 NOT NULL,
    checker_roles text[] NOT NULL,
    maker_roles text[] DEFAULT ARRAY[]::text[] NOT NULL,
    expiry_hours integer DEFAULT 72 NOT NULL,
    allow_emergency boolean DEFAULT false NOT NULL,
    ratification_hours integer DEFAULT 24 NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: approval_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.approval_requests (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    subject_type text NOT NULL,
    subject_id text NOT NULL,
    payload_diff_json jsonb NOT NULL,
    maker_reason text,
    mode public."ApprovalMode" DEFAULT 'STANDARD'::public."ApprovalMode" NOT NULL,
    base_version integer,
    expires_at timestamp(3) without time zone,
    ratify_due_at timestamp(3) without time zone,
    maker_user_id uuid NOT NULL,
    checker_user_id uuid,
    state public."ApprovalState" DEFAULT 'DRAFT'::public."ApprovalState" NOT NULL,
    rejection_reason text,
    risk_acceptance_note text,
    CONSTRAINT approval_requests_checker_not_maker_insert CHECK (((checker_user_id IS NULL) OR (checker_user_id <> maker_user_id)))
);

--
-- Name: assets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.assets (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    name text NOT NULL,
    mime public."AssetMime" NOT NULL,
    size_bytes integer NOT NULL,
    storage_key text NOT NULL,
    sha256 character(64) NOT NULL,
    storage_object_id uuid
);

--
-- Name: attempt_groups; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.attempt_groups (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    link_id uuid NOT NULL,
    customer_fingerprint character(64) NOT NULL,
    success_count integer DEFAULT 0 NOT NULL,
    CONSTRAINT attempt_groups_single_success CHECK ((success_count <= 1))
);

--
-- Name: attempt_step_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.attempt_step_logs (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    attempt_id uuid NOT NULL,
    gateway_version_id uuid NOT NULL,
    phase text NOT NULL,
    step_id uuid,
    step_order integer NOT NULL,
    redacted_request_json jsonb NOT NULL,
    redacted_response_text text NOT NULL,
    http_status integer,
    duration_ms integer,
    outcome text NOT NULL
);

--
-- Name: audit_chain_anchors; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_chain_anchors (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    last_seq_no bigint NOT NULL,
    last_row_hash character(64) NOT NULL,
    rows_verified_total bigint NOT NULL,
    rows_verified_this_run integer NOT NULL,
    key_id text NOT NULL,
    signature character(64) NOT NULL
);

--
-- Name: audit_log; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_log (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone NOT NULL,
    actor_id uuid NOT NULL,
    role text NOT NULL,
    action text NOT NULL,
    entity_type text NOT NULL,
    entity_id text NOT NULL,
    before_json jsonb NOT NULL,
    after_json jsonb NOT NULL,
    approval_request_id uuid
);

--
-- Name: audit_outbox; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_outbox (
    id uuid NOT NULL,
    actor_id uuid NOT NULL,
    actor_email character varying(191),
    role character varying(64) NOT NULL,
    action character varying(96) NOT NULL,
    entity_type character varying(64) NOT NULL,
    entity_id character varying(64) NOT NULL,
    merchant_id uuid,
    approval_request_id uuid,
    request_id character varying(64),
    client_ip character varying(45),
    user_agent text,
    before_json jsonb NOT NULL,
    after_json jsonb NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    shipped_at timestamp(3) with time zone,
    lease_until timestamp(3) with time zone
);

--
-- Name: audit_outbox_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_outbox_v2 (
    id uuid DEFAULT uuidv7() NOT NULL,
    seq bigint NOT NULL,
    actor_id uuid NOT NULL,
    actor_email text,
    role text NOT NULL,
    action text NOT NULL,
    entity_type text NOT NULL,
    entity_id text NOT NULL,
    merchant_id uuid,
    approval_request_id uuid,
    request_id text,
    client_ip text,
    user_agent text,
    before_json jsonb NOT NULL,
    after_json jsonb NOT NULL,
    shipped_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (created_at);

--
-- Name: audit_outbox_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_outbox_v2_default (
    id uuid DEFAULT uuidv7() NOT NULL,
    seq bigint NOT NULL,
    actor_id uuid NOT NULL,
    actor_email text,
    role text NOT NULL,
    action text NOT NULL,
    entity_type text NOT NULL,
    entity_id text NOT NULL,
    merchant_id uuid,
    approval_request_id uuid,
    request_id text,
    client_ip text,
    user_agent text,
    before_json jsonb NOT NULL,
    after_json jsonb NOT NULL,
    shipped_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
WITH (autovacuum_vacuum_scale_factor='0.01', fillfactor='80');

--
-- Name: audit_outbox_v2_seq_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.audit_outbox_v2 ALTER COLUMN seq ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.audit_outbox_v2_seq_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: background_jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.background_jobs (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    job_type public."BackgroundJobType" NOT NULL,
    reference_type text NOT NULL,
    reference_id text NOT NULL,
    payload_json jsonb NOT NULL,
    state public."BackgroundJobState" DEFAULT 'QUEUED'::public."BackgroundJobState" NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 5 NOT NULL,
    available_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    locked_at timestamp(3) without time zone,
    last_error text,
    completed_at timestamp(3) without time zone
);

--
-- Name: background_jobs_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.background_jobs_v2 (
    id bigint NOT NULL,
    job_type text NOT NULL,
    payload_json jsonb NOT NULL,
    state text DEFAULT 'PENDING'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    available_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    completed_at timestamp(3) with time zone,
    last_error text,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (created_at);

--
-- Name: background_jobs_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.background_jobs_v2_default (
    id bigint NOT NULL,
    job_type text NOT NULL,
    payload_json jsonb NOT NULL,
    state text DEFAULT 'PENDING'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    available_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    completed_at timestamp(3) with time zone,
    last_error text,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
WITH (autovacuum_vacuum_scale_factor='0.01', fillfactor='80');

--
-- Name: background_jobs_v2_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.background_jobs_v2 ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.background_jobs_v2_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: backup_catalog_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.backup_catalog_runs (
    id uuid NOT NULL,
    target character varying(32) NOT NULL,
    kind character varying(16) NOT NULL,
    engine character varying(16) NOT NULL,
    status character varying(24) NOT NULL,
    started_at timestamp(3) with time zone NOT NULL,
    completed_at timestamp(3) with time zone,
    duration_ms integer,
    size_bytes bigint,
    start_lsn character varying(32),
    end_lsn character varying(32),
    storage_targets jsonb NOT NULL,
    error_message text,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: backup_restore_drills; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.backup_restore_drills (
    id uuid NOT NULL,
    status character varying(24) NOT NULL,
    started_at timestamp(3) with time zone NOT NULL,
    completed_at timestamp(3) with time zone,
    duration_ms integer,
    target_time timestamp(3) with time zone,
    replayed_lsn character varying(32),
    double_entry_drift numeric(18,4) DEFAULT 0 NOT NULL,
    balance_mismatches integer DEFAULT 0 NOT NULL,
    audit_broken_links integer DEFAULT 0 NOT NULL,
    journal_line_count bigint DEFAULT 0 NOT NULL,
    checkpoints_json jsonb NOT NULL,
    error_message text,
    report_signature character varying(128),
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: beneficial_owners; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.beneficial_owners (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    full_name_ar text NOT NULL,
    full_name_en text,
    national_id_ciphertext text NOT NULL,
    national_id_hash character(64),
    date_of_birth date NOT NULL,
    nationality character(2) NOT NULL,
    ownership_percent numeric(5,2),
    role public."BeneficialOwnerRole" NOT NULL,
    pep_declared boolean DEFAULT false NOT NULL,
    screening_status public."ScreeningStatus" DEFAULT 'NOT_SCREENED'::public."ScreeningStatus" NOT NULL,
    active boolean DEFAULT true NOT NULL,
    valid_from timestamp(3) without time zone NOT NULL,
    valid_to timestamp(3) without time zone,
    full_name_bidx bytea,
    full_name_enc text,
    dob_enc text
);

--
-- Name: business_calendar; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.business_calendar (
    jurisdiction text NOT NULL,
    calendar_date date NOT NULL,
    kind text NOT NULL,
    label_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    CONSTRAINT business_calendar_kind_check CHECK ((kind = ANY (ARRAY['HOLIDAY'::text, 'HALF_DAY'::text, 'WORKDAY_OVERRIDE'::text])))
);

--
-- Name: case_types; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_types (
    code text NOT NULL,
    default_priority text NOT NULL,
    sla_policy text NOT NULL,
    labels_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    context_presenter text NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: cashout_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cashout_requests (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    wallet_id uuid NOT NULL,
    amount numeric(18,4) NOT NULL,
    destination_bank_json jsonb NOT NULL,
    state public."CashoutState" DEFAULT 'PENDING'::public."CashoutState" NOT NULL,
    adjustment_id uuid,
    idempotency_key text,
    requested_by_user_id uuid,
    destination_bank_enc text
);

--
-- Name: commission_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.commission_profiles (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid,
    application_id uuid,
    rail_code text NOT NULL,
    calc_type public."CommissionCalcType" NOT NULL,
    flat_fee numeric(18,4) DEFAULT 0 NOT NULL,
    percentage_rate numeric(8,6) DEFAULT 0 NOT NULL,
    tiers_json jsonb,
    min_fee numeric(18,4) DEFAULT 0 NOT NULL,
    max_fee numeric(18,4),
    fee_bearer_default public."FeeBearer" NOT NULL,
    rounding_mode text NOT NULL,
    effective_from timestamp(3) without time zone NOT NULL,
    effective_to timestamp(3) without time zone,
    version integer DEFAULT 1 NOT NULL,
    approval_request_id uuid,
    seed_key text
);

--
-- Name: communication_channel_status; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.communication_channel_status (
    channel text NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    last_test_at timestamp(3) with time zone,
    last_test_status text,
    last_test_error text,
    last_delivery_at timestamp(3) with time zone,
    last_delivery_status text,
    last_delivery_error text,
    consecutive_failures integer DEFAULT 0 NOT NULL,
    last_alert_at timestamp(3) with time zone
);

--
-- Name: config_definitions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.config_definitions (
    key text NOT NULL,
    schema_json jsonb NOT NULL,
    scopes text[] NOT NULL,
    default_json jsonb NOT NULL,
    sensitivity text NOT NULL,
    requires_approval text,
    reload_mode text DEFAULT 'live'::text NOT NULL,
    owner_team text DEFAULT 'platform'::text NOT NULL,
    labels_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    definition_version integer DEFAULT 1 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: confirmation_channels; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.confirmation_channels (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    route_id uuid,
    type public."ConfirmationChannelType" NOT NULL,
    path_token text NOT NULL,
    crypto_profile_id uuid,
    verify_method public."VerifyMethod" NOT NULL,
    signature_header text,
    timestamp_selector text,
    timestamp_tolerance_sec integer DEFAULT 300 NOT NULL,
    ip_allowlist jsonb,
    body_format public."BodyFormat" NOT NULL,
    correlation_selector text,
    dedupe_key_selector text,
    event_map jsonb NOT NULL,
    must_inquire boolean DEFAULT false NOT NULL,
    ack_status integer DEFAULT 200 NOT NULL,
    ack_body_template text,
    execution_plane public."GatewayEnvironmentType" NOT NULL
);

--
-- Name: credential_sets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.credential_sets (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_id uuid NOT NULL,
    env public."GatewayEnvironmentType" NOT NULL,
    owner_type public."CredentialOwnerType" NOT NULL,
    owner_merchant_id uuid,
    external_merchant_id text,
    settlement_target public."SettlementTarget" NOT NULL,
    entries_ciphertext jsonb NOT NULL,
    mtls_cert_ciphertext text,
    status public."CredentialStatus" DEFAULT 'UNTESTED'::public."CredentialStatus" NOT NULL,
    last_verified_at timestamp(3) without time zone,
    expires_at timestamp(3) without time zone
);

--
-- Name: crypto_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.crypto_profiles (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    name text NOT NULL,
    purpose public."CryptoPurpose" NOT NULL,
    algorithm public."CryptoAlgorithm" NOT NULL,
    secret_key_ref text,
    secret_key_encoding public."SecretKeyEncoding" NOT NULL,
    canonicalization_mode public."CanonicalizationMode" NOT NULL,
    template_string text,
    included_fields jsonb NOT NULL,
    excluded_fields jsonb NOT NULL,
    output_encoding public."OutputEncoding" NOT NULL,
    tolerance_seconds integer DEFAULT 300 NOT NULL,
    CONSTRAINT crypto_profiles_tolerance_seconds_check CHECK (((tolerance_seconds >= 0) AND (tolerance_seconds <= 86400)))
);

--
-- Name: currencies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.currencies (
    code text NOT NULL,
    minor_unit smallint DEFAULT 2 NOT NULL,
    active boolean DEFAULT true NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    CONSTRAINT currencies_code_iso_check CHECK ((code ~ '^[A-Z]{3}$'::text)),
    CONSTRAINT currencies_minor_unit_check CHECK (((minor_unit >= 0) AND (minor_unit <= 6)))
);

--
-- Name: deadline_stages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.deadline_stages (
    subject_type character varying(32) NOT NULL,
    subject_id character varying(64) NOT NULL,
    stage character varying(48) NOT NULL,
    fired_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    detail_json jsonb
);

--
-- Name: detail_change_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.detail_change_logs (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    actor_id uuid NOT NULL,
    merchant_id uuid,
    entity_type text NOT NULL,
    entity_id text NOT NULL,
    field_name text NOT NULL,
    old_value text,
    new_value text,
    approval_request_id uuid,
    source public."DetailChangeSource" NOT NULL,
    request_id text NOT NULL,
    client_ip text
);

--
-- Name: dispute_attachments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.dispute_attachments (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    dispute_id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    storage_object_id uuid NOT NULL,
    label character varying(255) NOT NULL,
    uploaded_by_id character varying(128) NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: disputes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.disputes (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    attempt_id uuid NOT NULL,
    gateway_id uuid NOT NULL,
    rail_id uuid NOT NULL,
    external_dispute_ref text NOT NULL,
    source public."DisputeSource" NOT NULL,
    reason_code text,
    amount numeric(18,4) NOT NULL,
    currency character(3) NOT NULL,
    status public."DisputeStatus" DEFAULT 'OPENED'::public."DisputeStatus" NOT NULL,
    opened_at timestamp(3) without time zone NOT NULL,
    evidence_due_at timestamp(3) without time zone,
    outcome_at timestamp(3) without time zone,
    adjustment_id text,
    evidence_json jsonb
);

--
-- Name: error_maps; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.error_maps (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    gateway_code text NOT NULL,
    canonical_error text NOT NULL,
    classification public."ErrorClassification" NOT NULL,
    retryable boolean DEFAULT false NOT NULL,
    counts_toward_lockout boolean DEFAULT false NOT NULL,
    counts_toward_breaker boolean DEFAULT false NOT NULL,
    customer_message_ar text,
    customer_message_en text,
    operator_hint text
);

--
-- Name: external_filing_adapters; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.external_filing_adapters (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    name text NOT NULL,
    authority text NOT NULL,
    kind public."FilingAdapterKind" DEFAULT 'MANUAL'::public."FilingAdapterKind" NOT NULL,
    status public."FilingAdapterStatus" DEFAULT 'ACTIVE'::public."FilingAdapterStatus" NOT NULL,
    endpoint_url text,
    auth_header_name text,
    auth_secret_ciphertext text,
    timeout_seconds integer DEFAULT 30 NOT NULL,
    config_json jsonb,
    created_by_user_id uuid,
    last_used_at timestamp(3) without time zone
);

--
-- Name: external_submissions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.external_submissions (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    report_id uuid NOT NULL,
    adapter_id uuid NOT NULL,
    status public."ExternalSubmissionStatus" DEFAULT 'PENDING'::public."ExternalSubmissionStatus" NOT NULL,
    request_sha256 character(64) NOT NULL,
    external_ref text,
    response_code integer,
    response_body text,
    submitted_at timestamp(3) without time zone,
    error_message text
);

--
-- Name: feature_flags; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.feature_flags (
    key text NOT NULL,
    description text NOT NULL,
    enabled boolean DEFAULT false NOT NULL,
    rules_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    updated_by uuid,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: financial_integrity_audit_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.financial_integrity_audit_runs (
    id uuid NOT NULL,
    execution_plane text NOT NULL,
    mode text NOT NULL,
    scope_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    cutoff_at timestamp with time zone NOT NULL,
    started_at timestamp with time zone DEFAULT now() NOT NULL,
    completed_at timestamp with time zone,
    status text NOT NULL,
    complete boolean DEFAULT false NOT NULL,
    cursor_state_json jsonb,
    payments_checked bigint DEFAULT 0 NOT NULL,
    journals_checked bigint DEFAULT 0 NOT NULL,
    shards_checked bigint DEFAULT 0 NOT NULL,
    findings_count bigint DEFAULT 0 NOT NULL,
    critical_count bigint DEFAULT 0 NOT NULL,
    summary_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    error_message text,
    triggered_by_user_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT financial_integrity_audit_runs_mode_check CHECK ((mode = ANY (ARRAY['INCREMENTAL'::text, 'FULL'::text, 'SCOPED'::text]))),
    CONSTRAINT financial_integrity_audit_runs_plane_check CHECK ((execution_plane = ANY (ARRAY['LIVE'::text, 'SANDBOX'::text]))),
    CONSTRAINT financial_integrity_audit_runs_status_check CHECK ((status = ANY (ARRAY['RUNNING'::text, 'COMPLETED'::text, 'FAILED'::text, 'PARTIAL'::text])))
);

--
-- Name: financial_integrity_findings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.financial_integrity_findings (
    id uuid NOT NULL,
    finding_key text NOT NULL,
    audit_run_id uuid,
    code text NOT NULL,
    severity text NOT NULL,
    status text DEFAULT 'OPEN'::text NOT NULL,
    execution_plane text NOT NULL,
    currency character(3),
    merchant_id uuid,
    application_id uuid,
    wallet_id uuid,
    source_entity_type text NOT NULL,
    source_entity_id text,
    source_reference text,
    journal_entry_id uuid,
    expected_account_id uuid,
    actual_account_id uuid,
    expected_amount numeric(18,4),
    actual_amount numeric(18,4),
    difference_amount numeric(18,4),
    confidence text DEFAULT 'HIGH'::text NOT NULL,
    remediation_category text NOT NULL,
    requires_maker_checker boolean DEFAULT true NOT NULL,
    auto_repair_safe boolean DEFAULT false NOT NULL,
    economic_correction_required boolean DEFAULT false NOT NULL,
    evidence_blocked boolean DEFAULT false NOT NULL,
    evidence_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    approval_request_id uuid,
    correction_journal_entry_id uuid,
    first_detected_at timestamp with time zone DEFAULT now() NOT NULL,
    last_detected_at timestamp with time zone DEFAULT now() NOT NULL,
    resolved_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT financial_integrity_findings_confidence_check CHECK ((confidence = ANY (ARRAY['HIGH'::text, 'MEDIUM'::text, 'LOW'::text]))),
    CONSTRAINT financial_integrity_findings_plane_check CHECK ((execution_plane = ANY (ARRAY['LIVE'::text, 'SANDBOX'::text]))),
    CONSTRAINT financial_integrity_findings_severity_check CHECK ((severity = ANY (ARRAY['P0'::text, 'P1'::text, 'P2'::text, 'INFO'::text]))),
    CONSTRAINT financial_integrity_findings_status_check CHECK ((status = ANY (ARRAY['OPEN'::text, 'CORRECTION_PENDING'::text, 'CORRECTED'::text, 'UNRESOLVED'::text, 'RESOLVED'::text, 'DISMISSED'::text])))
);

--
-- Name: flow_steps; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.flow_steps (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    flow_id uuid NOT NULL,
    order_index integer NOT NULL,
    type public."FlowStepType" NOT NULL,
    method text,
    url_template text,
    content_type public."ContentType",
    xml_template text,
    timeout_ms integer,
    success_check jsonb,
    side_effect public."SideEffect" NOT NULL,
    retry_policy public."RetryPolicy" NOT NULL,
    idempotency_config jsonb NOT NULL,
    point_of_no_return boolean DEFAULT false NOT NULL
);

--
-- Name: flows; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.flows (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    rail_id uuid,
    sub_mode text,
    phase public."FlowPhase" NOT NULL
);

--
-- Name: gateway_auth; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_auth (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    env text NOT NULL,
    method public."AuthMethod" NOT NULL,
    auth_apply public."AuthApply" NOT NULL,
    refresh_config_json jsonb
);

--
-- Name: gateway_environments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_environments (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    env public."GatewayEnvironmentType" NOT NULL,
    base_urls jsonb NOT NULL,
    allowed_hosts jsonb NOT NULL,
    inbound_ip_allowlist jsonb NOT NULL,
    outbound_egress_ips jsonb NOT NULL,
    enabled boolean DEFAULT true NOT NULL
);

--
-- Name: gateway_health_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_health_events (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    gateway_id uuid NOT NULL,
    from_state public."HealthState",
    to_state public."HealthState" NOT NULL,
    source public."RouteHealthEventSource" NOT NULL,
    reason text,
    evidence_json jsonb,
    actor_user_id uuid,
    approval_request_id uuid
);

--
-- Name: gateway_health_samples; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_health_samples (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    route_id uuid NOT NULL,
    window_start timestamp(3) without time zone NOT NULL,
    definitive_failures integer DEFAULT 0 NOT NULL,
    ambiguous_unknowns integer DEFAULT 0 NOT NULL,
    rate_limits_429 integer DEFAULT 0 NOT NULL,
    successes integer DEFAULT 0 NOT NULL,
    p50_ms integer,
    p95_ms integer,
    p99_ms integer,
    ignored_outcomes integer DEFAULT 0 NOT NULL
);

--
-- Name: gateway_inquiry_schedules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_inquiry_schedules (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    attempt_id uuid NOT NULL,
    operator_case_id uuid,
    source public."GatewayInquiryScheduleSource" DEFAULT 'OPERATOR_CASE'::public."GatewayInquiryScheduleSource" NOT NULL,
    status public."GatewayInquiryScheduleStatus" DEFAULT 'SCHEDULED'::public."GatewayInquiryScheduleStatus" NOT NULL,
    scheduled_by_user_id uuid,
    reason text,
    checklist jsonb,
    previous_next_check_at timestamp(3) without time zone,
    window_started_at timestamp(3) without time zone,
    next_run_at timestamp(3) without time zone NOT NULL,
    last_run_at timestamp(3) without time zone,
    attempts integer DEFAULT 0 NOT NULL,
    last_result text,
    last_error text,
    completed_at timestamp(3) without time zone,
    cancelled_at timestamp(3) without time zone,
    cancelled_by_user_id uuid,
    cancel_reason text
);

--
-- Name: gateway_settings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_settings (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    amount_scale integer NOT NULL,
    amount_precision integer NOT NULL,
    amount_rounding text NOT NULL,
    amount_format text NOT NULL,
    reference_format jsonb NOT NULL,
    session_ttl_seconds integer NOT NULL,
    otp_ttl_seconds integer NOT NULL,
    otp_resend_cooldown_seconds integer NOT NULL,
    max_otp_attempts integer DEFAULT 3 NOT NULL,
    supports_status_check boolean DEFAULT false NOT NULL,
    status_check_min_age_seconds integer,
    supports_idempotency_key boolean DEFAULT false NOT NULL,
    supports_cancel boolean DEFAULT false NOT NULL,
    rate_limit_per_second integer,
    concurrency_cap integer,
    timeout_ms integer DEFAULT 15000 NOT NULL,
    max_response_bytes integer DEFAULT 2097152 NOT NULL,
    gateway_timezone text DEFAULT 'Africa/Tripoli'::text NOT NULL,
    otp_resend_max_attempts integer DEFAULT 3 NOT NULL
);

--
-- Name: gateway_status_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_status_events (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    gateway_id uuid NOT NULL,
    from_status public."GatewayStatus",
    to_status public."GatewayStatus" NOT NULL,
    action text NOT NULL,
    reason_code text,
    reason text,
    actor_user_id uuid,
    approval_request_id uuid
);

--
-- Name: gateway_version_evidence; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_version_evidence (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    evidence_json jsonb NOT NULL,
    ran_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: gateway_versions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_versions (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_id uuid NOT NULL,
    version_number integer NOT NULL,
    snapshot_ciphertext text NOT NULL,
    content_hash character(64) NOT NULL,
    state public."GatewayVersionState" DEFAULT 'DRAFT'::public."GatewayVersionState" NOT NULL,
    created_by uuid NOT NULL,
    approval_request_id uuid,
    change_note text,
    rollback_version_id uuid
);

--
-- Name: gateway_wire_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateway_wire_logs (
    id uuid DEFAULT uuidv7() NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    attempt_id uuid,
    gateway_id uuid,
    route_id uuid,
    phase text NOT NULL,
    method text NOT NULL,
    url text NOT NULL,
    request_headers_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    request_body_redacted text,
    response_status integer,
    response_headers_json jsonb,
    response_body_redacted text,
    latency_ms integer,
    error_code text,
    provider_source public."ProviderSource",
    provider_environment public."ProviderEnvironment"
);

--
-- Name: gateways; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gateways (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    operator text NOT NULL,
    country character(2) DEFAULT 'LY'::bpchar NOT NULL,
    aliases jsonb NOT NULL,
    kind public."GatewayKind" NOT NULL,
    status public."GatewayStatus" DEFAULT 'DRAFT'::public."GatewayStatus" NOT NULL,
    active_version_id uuid,
    verification_state public."GatewayVerificationState" DEFAULT 'UNVERIFIED'::public."GatewayVerificationState" NOT NULL,
    risk_class public."GatewayRiskClass" DEFAULT 'NORMAL'::public."GatewayRiskClass" NOT NULL,
    metadata jsonb,
    health_state public."HealthState" DEFAULT 'HEALTHY'::public."HealthState" NOT NULL,
    health_computed_state public."HealthState" DEFAULT 'HEALTHY'::public."HealthState" NOT NULL,
    health_computed_reason text,
    health_computed_at timestamp(3) without time zone,
    health_override_state public."HealthState",
    health_override_reason text,
    health_override_set_at timestamp(3) without time zone,
    health_override_set_by uuid,
    health_override_expires_at timestamp(3) without time zone,
    health_override_approval_id uuid,
    health_reason text,
    health_changed_at timestamp(3) without time zone,
    health_consecutive_failures integer DEFAULT 0 NOT NULL,
    health_probe_successes integer DEFAULT 0 NOT NULL,
    health_probe_failures integer DEFAULT 0 NOT NULL,
    health_last_probe_at timestamp(3) without time zone,
    health_next_probe_at timestamp(3) without time zone,
    provider_family text NOT NULL,
    provider_source public."ProviderSource" NOT NULL,
    provider_environment public."ProviderEnvironment" NOT NULL,
    provenance text NOT NULL,
    contract_version text,
    contract_hash text,
    CONSTRAINT gateways_provider_pair_check CHECK ((((provider_source = 'EMULATED_FAKE_RAILS'::public."ProviderSource") AND (provider_environment = 'EMULATOR'::public."ProviderEnvironment")) OR ((provider_source = 'OFFICIAL_PROVIDER'::public."ProviderSource") AND (provider_environment = ANY (ARRAY['SANDBOX'::public."ProviderEnvironment", 'PRODUCTION'::public."ProviderEnvironment"])))))
);

--
-- Name: gl_account_shards; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gl_account_shards (
    gl_account_id uuid NOT NULL,
    shard_id smallint DEFAULT 0 NOT NULL,
    current_balance numeric(18,4) DEFAULT 0 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    line_seq bigint DEFAULT 0 NOT NULL,
    CONSTRAINT gl_account_shards_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='70', autovacuum_vacuum_scale_factor='0.01', autovacuum_vacuum_threshold='50');

--
-- Name: gl_accounts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gl_accounts (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    account_type public."GlAccountType" NOT NULL,
    owner_id text,
    gateway_id uuid,
    credential_set_id uuid,
    env text,
    currency character(3) NOT NULL,
    seed_key text,
    shard_count smallint DEFAULT 1 NOT NULL,
    shard_scaled_at timestamp(3) with time zone,
    lifecycle_status text DEFAULT 'ACTIVE'::text NOT NULL,
    CONSTRAINT gl_accounts_lifecycle_status_check CHECK ((lifecycle_status = ANY (ARRAY['ACTIVE'::text, 'ARCHIVED'::text]))),
    CONSTRAINT gl_accounts_shard_count_range CHECK (((shard_count >= 1) AND (shard_count <= 256)))
);

--
-- Name: gl_shard_checkpoints; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gl_shard_checkpoints (
    gl_account_id uuid NOT NULL,
    shard_id smallint NOT NULL,
    checkpoint_balance numeric(18,4) DEFAULT 0 NOT NULL,
    checkpoint_seq bigint DEFAULT 0 NOT NULL,
    checkpoint_at timestamp(3) with time zone,
    verified_at timestamp(3) with time zone,
    status text DEFAULT 'OK'::text NOT NULL,
    failure_kind text,
    consecutive_failures integer DEFAULT 0 NOT NULL,
    last_failure_at timestamp(3) with time zone,
    baseline_seq bigint DEFAULT 0 NOT NULL,
    CONSTRAINT gl_shard_checkpoints_status_check CHECK ((status = ANY (ARRAY['OK'::text, 'GAP'::text, 'PARITY'::text])))
);

--
-- Name: gl_shard_repairs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.gl_shard_repairs (
    id uuid NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    gl_account_id uuid NOT NULL,
    shard_id smallint NOT NULL,
    kind text NOT NULL,
    mode text NOT NULL,
    plan_hash text NOT NULL,
    before_balance numeric(18,4) NOT NULL,
    after_balance numeric(18,4) NOT NULL,
    delta numeric(18,4) NOT NULL,
    before_line_seq bigint NOT NULL,
    after_line_seq bigint NOT NULL,
    before_checkpoint_seq bigint NOT NULL,
    after_checkpoint_seq bigint NOT NULL,
    baseline_seq_after bigint NOT NULL,
    actor_id uuid,
    reason text NOT NULL,
    approval_request_id uuid,
    details_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    CONSTRAINT gl_shard_repairs_kind_check CHECK ((kind = ANY (ARRAY['RECOMPUTE'::text, 'REBASELINE'::text]))),
    CONSTRAINT gl_shard_repairs_mode_check CHECK ((mode = ANY (ARRAY['AUTO'::text, 'MANUAL'::text, 'APPROVED'::text])))
);

--
-- Name: idempotency_records; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.idempotency_records (
    scope_key text NOT NULL,
    idempotency_key text NOT NULL,
    request_hash text NOT NULL,
    response_status integer NOT NULL,
    response_body_json jsonb NOT NULL,
    expires_at timestamp(3) with time zone NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: inbound_event_dedupe; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.inbound_event_dedupe (
    gateway_code text NOT NULL,
    dedupe_key text NOT NULL,
    event_id bigint NOT NULL,
    claimed_by text,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: inbound_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.inbound_events (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    channel_id uuid NOT NULL,
    gateway_id uuid NOT NULL,
    env text NOT NULL,
    raw_body_bytes bytea NOT NULL,
    redacted_headers_json jsonb NOT NULL,
    source_ip text NOT NULL,
    verified boolean NOT NULL,
    verification_error text,
    dedupe_key character(64) NOT NULL,
    attempt_id uuid,
    received_at timestamp(3) without time zone NOT NULL,
    processed_at timestamp(3) without time zone,
    processing_result text,
    claimed_at timestamp(3) with time zone,
    claimed_by text
);

--
-- Name: inbound_events_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.inbound_events_v2 (
    id bigint NOT NULL,
    gateway_code text NOT NULL,
    dedupe_key text NOT NULL,
    headers_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    raw_body bytea NOT NULL,
    signature_verified boolean DEFAULT false NOT NULL,
    status text DEFAULT 'RECEIVED'::text NOT NULL,
    processed_at timestamp(3) with time zone,
    last_error text,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    claimed_at timestamp(3) with time zone,
    claimed_by text
)
PARTITION BY RANGE (created_at);

--
-- Name: inbound_events_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.inbound_events_v2_default (
    id bigint NOT NULL,
    gateway_code text NOT NULL,
    dedupe_key text NOT NULL,
    headers_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    raw_body bytea NOT NULL,
    signature_verified boolean DEFAULT false NOT NULL,
    status text DEFAULT 'RECEIVED'::text NOT NULL,
    processed_at timestamp(3) with time zone,
    last_error text,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    claimed_at timestamp(3) with time zone,
    claimed_by text
)
WITH (autovacuum_vacuum_scale_factor='0.01', fillfactor='80');

--
-- Name: inbound_events_v2_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.inbound_events_v2 ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.inbound_events_v2_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: incident_action_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.incident_action_items (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    incident_id uuid NOT NULL,
    title text NOT NULL,
    owner_user_id uuid,
    priority integer DEFAULT 3 NOT NULL,
    status public."IncidentActionStatus" DEFAULT 'OPEN'::public."IncidentActionStatus" NOT NULL,
    due_at timestamp(3) without time zone,
    completed_at timestamp(3) without time zone,
    notes text
);

--
-- Name: incident_communications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.incident_communications (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    incident_id uuid NOT NULL,
    channel public."IncidentCommunicationChannel" NOT NULL,
    audience text NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    sent_at timestamp(3) without time zone,
    sent_by_user_id uuid,
    external_ref text
);

--
-- Name: incident_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.incident_links (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    incident_id uuid NOT NULL,
    link_type public."IncidentLinkType" NOT NULL,
    target_id text NOT NULL,
    label text
);

--
-- Name: incident_responders; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.incident_responders (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    incident_id uuid NOT NULL,
    user_id uuid,
    name text NOT NULL,
    role text NOT NULL,
    is_commander boolean DEFAULT false NOT NULL,
    paged_at timestamp(3) without time zone,
    acknowledged_at timestamp(3) without time zone,
    released_at timestamp(3) without time zone
);

--
-- Name: incident_timeline_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.incident_timeline_entries (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    incident_id uuid NOT NULL,
    occurred_at timestamp(3) without time zone NOT NULL,
    type public."IncidentTimelineType" NOT NULL,
    actor_user_id uuid,
    actor_name text,
    summary text NOT NULL,
    detail_json jsonb
);

--
-- Name: incidents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.incidents (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    reference text NOT NULL,
    title text NOT NULL,
    summary text,
    category public."IncidentCategory" DEFAULT 'OTHER'::public."IncidentCategory" NOT NULL,
    severity public."IncidentSeverity" DEFAULT 'SEV3'::public."IncidentSeverity" NOT NULL,
    status public."IncidentStatus" DEFAULT 'DETECTED'::public."IncidentStatus" NOT NULL,
    impact_scope public."IncidentImpactScope" DEFAULT 'PLATFORM'::public."IncidentImpactScope" NOT NULL,
    detected_at timestamp(3) without time zone NOT NULL,
    declared_at timestamp(3) without time zone,
    contained_at timestamp(3) without time zone,
    resolved_at timestamp(3) without time zone,
    closed_at timestamp(3) without time zone,
    commander_user_id uuid,
    reporter_user_id uuid,
    affected_services text[] DEFAULT ARRAY[]::text[] NOT NULL,
    affected_merchant_ids uuid[] DEFAULT ARRAY[]::uuid[] NOT NULL,
    affected_attempt_ids uuid[] DEFAULT ARRAY[]::uuid[] NOT NULL,
    regulators_notified boolean DEFAULT false NOT NULL,
    regulatory_report_id uuid,
    postmortem_required boolean DEFAULT false NOT NULL,
    postmortem_due_at timestamp(3) without time zone,
    root_cause text,
    postmortem_summary text,
    postmortem_json jsonb,
    closed_by_user_id uuid
);

--
-- Name: join_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.join_requests (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    submitted_by_user_id uuid NOT NULL,
    status public."JoinRequestStatus" DEFAULT 'DRAFT'::public."JoinRequestStatus" NOT NULL,
    onboarding_channel public."OnboardingChannel" NOT NULL,
    submitted_at timestamp(3) without time zone,
    assigned_reviewer_id uuid,
    sla_due_at timestamp(3) without time zone NOT NULL,
    screening_id uuid,
    proposed_risk_tier public."RiskTier" DEFAULT 'STANDARD'::public."RiskTier" NOT NULL,
    four_eyes_required boolean DEFAULT true NOT NULL,
    four_eyes_reasons jsonb,
    decision text,
    decision_reason_code text,
    decision_notes text,
    info_request_json jsonb,
    profile_json jsonb,
    review_checklist_json jsonb,
    duplicate_flags_json jsonb,
    sla_paused_at timestamp(3) without time zone,
    sla_remaining_seconds integer,
    last_screened_at timestamp(3) without time zone,
    resubmission_of_id uuid,
    approval_request_id uuid
);

--
-- Name: journal_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_entries (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone NOT NULL,
    ref_type public."JournalRefType" NOT NULL,
    ref_id text NOT NULL,
    description text NOT NULL,
    payload_hash text
)
WITH (autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
PARTITION BY RANGE (created_at);

--
-- Name: journal_lines_2023_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_01 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_02; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_02 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_03; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_03 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_04; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_04 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_05; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_05 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_06; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_06 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_07; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_07 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_08; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_08 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_09; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_09 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_10; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_10 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_11; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_11 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2023_12; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2023_12 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_01 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_02; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_02 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_03; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_03 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_04; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_04 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_05; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_05 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_06; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_06 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_07; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_07 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_08; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_08 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_09; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_09 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_10; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_10 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_11; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_11 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2024_12; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2024_12 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_01 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_02; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_02 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_03; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_03 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_04; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_04 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_05; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_05 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_06; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_06 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_07; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_07 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_08; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_08 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_09; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_09 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_10; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_10 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_11; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_11 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2025_12; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2025_12 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_01 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_02; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_02 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_03; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_03 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_04; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_04 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_05; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_05 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_06; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_06 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_07; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_07 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_08; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_08 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_09; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_09 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_10; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_10 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_11; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_11 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2026_12; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2026_12 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_01 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_02; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_02 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_03; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_03 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_04; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_04 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_05; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_05 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_06; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_06 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_07; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_07 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_08; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_08 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_09; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_09 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_10; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_10 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_11; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_11 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2027_12; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2027_12 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_01 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_02; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_02 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_03; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_03 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_04; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_04 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_05; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_05 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_06; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_06 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_07; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_07 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_08; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_08 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_09; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_09 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_10; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_10 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_2028_11; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_2028_11 (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_v2 (
    id uuid DEFAULT uuidv7() NOT NULL,
    entry_id uuid NOT NULL,
    gl_account_id uuid NOT NULL,
    direction public."JournalDirection" NOT NULL,
    amount numeric(18,4) NOT NULL,
    shard_id smallint DEFAULT 0 NOT NULL,
    shard_seq bigint NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    CONSTRAINT journal_lines_v2_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_v2_shard_seq_positive CHECK ((shard_seq > 0))
)
PARTITION BY RANGE (created_at);

--
-- Name: journal_lines_all; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.journal_lines_all AS
 SELECT journal_lines.id,
    journal_lines.entry_id,
    journal_lines.gl_account_id,
    journal_lines.direction,
    journal_lines.amount,
    journal_lines.shard_id,
    journal_lines.shard_seq,
    (journal_lines.created_at AT TIME ZONE 'UTC'::text) AS created_at
   FROM public.journal_lines
UNION ALL
 SELECT journal_lines_v2.id,
    journal_lines_v2.entry_id,
    journal_lines_v2.gl_account_id,
    journal_lines_v2.direction,
    journal_lines_v2.amount,
    journal_lines_v2.shard_id,
    journal_lines_v2.shard_seq,
    journal_lines_v2.created_at
   FROM public.journal_lines_v2;

--
-- Name: journal_lines_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_default (
    id uuid CONSTRAINT journal_lines_id_not_null1 NOT NULL,
    entry_id uuid CONSTRAINT journal_lines_entry_id_not_null1 NOT NULL,
    gl_account_id uuid CONSTRAINT journal_lines_gl_account_id_not_null1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT journal_lines_created_at_not_null1 NOT NULL,
    updated_at timestamp(3) without time zone CONSTRAINT journal_lines_updated_at_not_null1 NOT NULL,
    amount numeric(18,4) CONSTRAINT journal_lines_amount_not_null1 NOT NULL,
    direction public."JournalDirection" CONSTRAINT journal_lines_direction_not_null1 NOT NULL,
    shard_id smallint NOT NULL,
    shard_seq bigint NOT NULL,
    CONSTRAINT journal_lines_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
)
WITH (fillfactor='100', autovacuum_vacuum_insert_scale_factor='0.01', autovacuum_vacuum_insert_threshold='1000', autovacuum_analyze_scale_factor='0.02');

--
-- Name: journal_lines_v2_2026_12; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_v2_2026_12 (
    id uuid DEFAULT uuidv7() NOT NULL,
    entry_id uuid NOT NULL,
    gl_account_id uuid NOT NULL,
    direction public."JournalDirection" NOT NULL,
    amount numeric(18,4) NOT NULL,
    shard_id smallint DEFAULT 0 NOT NULL,
    shard_seq bigint NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    CONSTRAINT journal_lines_v2_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_v2_shard_seq_positive CHECK ((shard_seq > 0))
);

--
-- Name: journal_lines_v2_2027_01; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_v2_2027_01 (
    id uuid DEFAULT uuidv7() NOT NULL,
    entry_id uuid NOT NULL,
    gl_account_id uuid NOT NULL,
    direction public."JournalDirection" NOT NULL,
    amount numeric(18,4) NOT NULL,
    shard_id smallint DEFAULT 0 NOT NULL,
    shard_seq bigint NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    CONSTRAINT journal_lines_v2_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_v2_shard_seq_positive CHECK ((shard_seq > 0))
);

--
-- Name: journal_lines_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.journal_lines_v2_default (
    id uuid DEFAULT uuidv7() NOT NULL,
    entry_id uuid NOT NULL,
    gl_account_id uuid NOT NULL,
    direction public."JournalDirection" NOT NULL,
    amount numeric(18,4) NOT NULL,
    shard_id smallint DEFAULT 0 NOT NULL,
    shard_seq bigint NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    CONSTRAINT journal_lines_v2_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT journal_lines_v2_shard_seq_positive CHECK ((shard_seq > 0))
);

--
-- Name: jurisdictions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.jurisdictions (
    code text NOT NULL,
    name_json jsonb NOT NULL,
    timezone text NOT NULL,
    business_weekdays smallint[] NOT NULL,
    base_currency text NOT NULL,
    regulator_code text NOT NULL,
    active boolean DEFAULT true NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: kyb_documents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kyb_documents (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    join_request_id uuid,
    subject_type public."KybSubjectType" NOT NULL,
    subject_id text NOT NULL,
    doc_type public."KybDocumentType" NOT NULL,
    storage_key text NOT NULL,
    original_file_name text,
    sha256 character(64) NOT NULL,
    mime text NOT NULL,
    size_bytes integer NOT NULL,
    av_status public."AvStatus" DEFAULT 'PENDING'::public."AvStatus" NOT NULL,
    status public."KybDocumentStatus" DEFAULT 'UPLOADED'::public."KybDocumentStatus" NOT NULL,
    uploaded_by uuid,
    reviewed_by uuid,
    reviewed_at timestamp(3) without time zone,
    expires_on date,
    rejection_reason_code text,
    review_notes text,
    duplicate_justification text,
    status_changed_at timestamp(3) without time zone,
    expiry_notice_30_sent_at timestamp(3) without time zone,
    expiry_notice_7_sent_at timestamp(3) without time zone,
    expired_at timestamp(3) without time zone,
    av_scanned_at timestamp(3) without time zone,
    av_engine text,
    av_signature text,
    av_scan_attempts integer DEFAULT 0 NOT NULL,
    av_next_scan_at timestamp(3) without time zone,
    av_last_error text,
    storage_object_id uuid
);

--
-- Name: kyb_revalidation_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kyb_revalidation_requests (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    join_request_id uuid,
    document_id uuid,
    doc_type public."KybDocumentType" NOT NULL,
    reason_code text NOT NULL,
    message text NOT NULL,
    status public."KybRevalidationStatus" DEFAULT 'OPEN'::public."KybRevalidationStatus" NOT NULL,
    requested_by uuid NOT NULL,
    requested_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    due_at timestamp(3) without time zone,
    fulfilled_at timestamp(3) without time zone,
    fulfilled_document_id uuid,
    resolution_notes text
);

--
-- Name: ledger_archive_manifests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ledger_archive_manifests (
    id uuid DEFAULT uuidv7() NOT NULL,
    gl_account_id uuid NOT NULL,
    shard_id smallint NOT NULL,
    archived_through_seq bigint NOT NULL,
    line_count bigint NOT NULL,
    debit_sum numeric(18,4) NOT NULL,
    credit_sum numeric(18,4) NOT NULL,
    manifest_hash text NOT NULL,
    object_key text NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: manual_instructions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.manual_instructions (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    rail_id uuid NOT NULL,
    instructions_ar text NOT NULL,
    instructions_en text NOT NULL,
    destination_account_template text,
    reference_format text,
    proof_upload_allowed boolean DEFAULT false NOT NULL,
    operator_sla_minutes integer,
    auto_expiry_minutes integer
);

--
-- Name: merchant_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_events (
    id bigint NOT NULL,
    merchant_id uuid NOT NULL,
    application_id uuid,
    event_type text NOT NULL,
    schema_version text DEFAULT '1.0'::text NOT NULL,
    payload_json jsonb NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (created_at);

--
-- Name: merchant_events_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_events_default (
    id bigint NOT NULL,
    merchant_id uuid NOT NULL,
    application_id uuid,
    event_type text NOT NULL,
    schema_version text DEFAULT '1.0'::text NOT NULL,
    payload_json jsonb NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: merchant_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.merchant_events ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.merchant_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: merchant_report_asset_bundles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_report_asset_bundles (
    id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    bundle_sha256 character(64) NOT NULL,
    storage_key text NOT NULL,
    total_bytes integer NOT NULL,
    file_count integer NOT NULL,
    manifest_json jsonb NOT NULL,
    uploaded_by_user_id uuid NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    storage_object_id uuid
);

--
-- Name: merchant_report_chrome_specs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_report_chrome_specs (
    id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    code character varying(64) NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    name character varying(120) NOT NULL,
    chrome_type public."ReportChromeType" NOT NULL,
    status public."ReportSpecStatus" DEFAULT 'DRAFT'::public."ReportSpecStatus" NOT NULL,
    is_default_for_merchant boolean DEFAULT false NOT NULL,
    default_revoked_at timestamp(3) with time zone,
    default_revoked_reason character varying(64),
    engine_version character varying(32) DEFAULT '1.0.0'::character varying NOT NULL,
    spec_schema_version character varying(16) DEFAULT '1.0'::character varying NOT NULL,
    authoring_transcript_version character varying(16),
    supported_locales text[] DEFAULT ARRAY[]::text[] NOT NULL,
    spec_json jsonb NOT NULL,
    spec_sha256 character varying(64) NOT NULL,
    asset_bundle_id uuid,
    created_by_user_id uuid NOT NULL,
    published_by_user_id uuid,
    published_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: merchant_report_execution_audit; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_report_execution_audit (
    id uuid NOT NULL,
    merchant_spec_id uuid,
    merchant_id uuid NOT NULL,
    report_code character varying(64) NOT NULL,
    report_version integer NOT NULL,
    actor_user_id uuid NOT NULL,
    actor_role character varying(48) NOT NULL,
    selected_locale character varying(16) NOT NULL,
    inputs_redacted_json jsonb NOT NULL,
    row_count_total integer NOT NULL,
    duration_ms integer NOT NULL,
    served_by_node character varying(64) NOT NULL,
    verification_sha256 character varying(64) NOT NULL,
    render_target character varying(32) DEFAULT 'CLIENT_PAGED_VECTOR'::character varying NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    engine_version character varying(32) DEFAULT '1.0.0'::character varying NOT NULL,
    spec_schema_version character varying(16) DEFAULT '1.0'::character varying NOT NULL
);

--
-- Name: merchant_report_rate_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_report_rate_events (
    id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    action character varying(16) NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: merchant_report_specs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_report_specs (
    id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    code character varying(64) NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    category character varying(48) NOT NULL,
    status public."ReportSpecStatus" DEFAULT 'DRAFT'::public."ReportSpecStatus" NOT NULL,
    is_latest_published boolean DEFAULT false NOT NULL,
    supported_locales text[] DEFAULT ARRAY[]::text[] NOT NULL,
    default_locale character varying(16) DEFAULT 'en'::character varying NOT NULL,
    spec_json jsonb NOT NULL,
    spec_sha256 character varying(64) NOT NULL,
    verification_report_json jsonb,
    asset_bundle_id uuid,
    created_by_user_id uuid NOT NULL,
    published_by_user_id uuid,
    published_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    engine_version character varying(32) DEFAULT '1.0.0'::character varying NOT NULL,
    spec_schema_version character varying(16) DEFAULT '1.0'::character varying NOT NULL,
    authoring_transcript_version character varying(16)
);

--
-- Name: merchant_report_studio_status; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_report_studio_status (
    merchant_id uuid NOT NULL,
    suspended_at timestamp(3) with time zone,
    suspended_by_user_id uuid,
    reason text,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: merchant_webhook_deliveries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_webhook_deliveries (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    endpoint_id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    event_id text NOT NULL,
    event_type text NOT NULL,
    body text NOT NULL,
    status text DEFAULT 'PENDING'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    next_attempt_at timestamp(3) without time zone,
    last_attempt_at timestamp(3) without time zone,
    last_status_code integer,
    last_latency_ms integer,
    last_error text,
    delivered_at timestamp(3) without time zone,
    parked_at timestamp(3) without time zone,
    park_reason text,
    CONSTRAINT merchant_webhook_deliveries_status_check CHECK ((status = ANY (ARRAY['PENDING'::text, 'DELIVERED'::text, 'PARKED'::text])))
);

--
-- Name: merchant_webhook_deliveries_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_webhook_deliveries_v2 (
    id bigint NOT NULL,
    endpoint_id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    event_type text NOT NULL,
    payload_json jsonb NOT NULL,
    status text DEFAULT 'PENDING'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    delivered_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (created_at);

--
-- Name: merchant_webhook_deliveries_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_webhook_deliveries_v2_default (
    id bigint NOT NULL,
    endpoint_id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    event_type text NOT NULL,
    payload_json jsonb NOT NULL,
    status text DEFAULT 'PENDING'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    delivered_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
WITH (autovacuum_vacuum_scale_factor='0.01', fillfactor='80');

--
-- Name: merchant_webhook_deliveries_v2_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.merchant_webhook_deliveries_v2 ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.merchant_webhook_deliveries_v2_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: merchant_webhook_endpoints; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchant_webhook_endpoints (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    application_id uuid NOT NULL,
    url text NOT NULL,
    description text,
    event_types jsonb DEFAULT '[]'::jsonb NOT NULL,
    status text DEFAULT 'ACTIVE'::text NOT NULL,
    disabled_reason text,
    disabled_at timestamp(3) without time zone,
    secret_ciphertext text NOT NULL,
    previous_secret_ciphertext text,
    previous_secret_expires_at timestamp(3) without time zone,
    secret_rotated_at timestamp(3) without time zone,
    failing_since timestamp(3) without time zone,
    last_success_at timestamp(3) without time zone,
    last_failure_at timestamp(3) without time zone,
    CONSTRAINT merchant_webhook_endpoints_status_check CHECK ((status = ANY (ARRAY['ACTIVE'::text, 'DISABLED'::text])))
);

--
-- Name: merchants; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.merchants (
    id uuid NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    legal_name text NOT NULL,
    trade_name text NOT NULL,
    display_name text,
    logo_url text,
    support_email text,
    support_phone text,
    tax_id text,
    registration_no text,
    business_category text,
    status public."MerchantStatus" DEFAULT 'PENDING'::public."MerchantStatus" NOT NULL,
    kyb_status public."KybStatus" DEFAULT 'UNVERIFIED'::public."KybStatus" NOT NULL,
    risk_tier public."RiskTier" DEFAULT 'STANDARD'::public."RiskTier" NOT NULL,
    onboarding_channel text NOT NULL,
    country character(2) NOT NULL,
    contact_phone text,
    contact_email text,
    activated_at timestamp(3) without time zone,
    suspended_at timestamp(3) without time zone,
    suspension_reason_code text,
    suspension_notes text,
    closed_at timestamp(3) without time zone,
    closed_reason_code text,
    closed_notes text,
    commission_receivable_ceiling numeric(18,4),
    negative_balance_ceiling numeric(18,4) DEFAULT 0 NOT NULL,
    payout_bank_details_json jsonb,
    payout_account_hash character(64),
    next_kyb_review_at timestamp(3) without time zone,
    contact_email_bidx bytea,
    contact_email_enc text,
    contact_phone_bidx bytea,
    contact_phone_enc text,
    support_email_bidx bytea,
    support_email_enc text,
    support_phone_bidx bytea,
    support_phone_enc text,
    tax_id_bidx bytea,
    tax_id_enc text,
    registration_no_bidx bytea,
    registration_no_enc text,
    payout_bank_details_enc text
);

--
-- Name: mfa_challenges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.mfa_challenges (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    user_id uuid NOT NULL,
    channel text NOT NULL,
    code_hash character(64) NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 5 NOT NULL,
    consumed_at timestamp(3) without time zone,
    locked_at timestamp(3) without time zone,
    expires_at timestamp(3) without time zone NOT NULL,
    ip text,
    purpose text DEFAULT 'LOGIN_MFA'::text NOT NULL,
    delivery_channels jsonb,
    destination_masked jsonb
);

--
-- Name: notification_templates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notification_templates (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    code text NOT NULL,
    channel public."NotificationChannel" NOT NULL,
    lang public."NotificationLang" NOT NULL,
    subject_template text,
    body_template text NOT NULL,
    confidentiality_class public."ConfidentialityClass" NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    active boolean DEFAULT true NOT NULL
);

--
-- Name: notifications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notifications (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    event_id text NOT NULL,
    recipient_user_id uuid,
    recipient_merchant_id uuid,
    address_masked text NOT NULL,
    address_ciphertext text NOT NULL,
    template_code text NOT NULL,
    channel public."NotificationChannel" NOT NULL,
    lang public."NotificationLang" NOT NULL,
    payload_json jsonb NOT NULL,
    status public."NotificationStatus" DEFAULT 'QUEUED'::public."NotificationStatus" NOT NULL,
    provider_message_id text,
    attempts integer DEFAULT 0 NOT NULL,
    next_attempt_at timestamp(3) without time zone,
    last_error text,
    sent_at timestamp(3) with time zone,
    delivered_at timestamp(3) with time zone
);

--
-- Name: notifications_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notifications_v2 (
    id bigint NOT NULL,
    channel text NOT NULL,
    merchant_id uuid,
    recipient text NOT NULL,
    template_code text NOT NULL,
    payload_json jsonb NOT NULL,
    status text DEFAULT 'QUEUED'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    sent_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (created_at);

--
-- Name: notifications_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notifications_v2_default (
    id bigint NOT NULL,
    channel text NOT NULL,
    merchant_id uuid,
    recipient text NOT NULL,
    template_code text NOT NULL,
    payload_json jsonb NOT NULL,
    status text DEFAULT 'QUEUED'::text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    sent_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
WITH (autovacuum_vacuum_scale_factor='0.01', fillfactor='80');

--
-- Name: notifications_v2_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.notifications_v2 ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.notifications_v2_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: oauth_login_tickets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.oauth_login_tickets (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    token_hash character(64) NOT NULL,
    user_id uuid NOT NULL,
    expires_at timestamp(3) without time zone NOT NULL,
    consumed_at timestamp(3) without time zone
);

--
-- Name: oauth_states; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.oauth_states (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    state_hash character(64) NOT NULL,
    mode text NOT NULL,
    return_path text NOT NULL,
    redirect_uri text NOT NULL,
    nonce text NOT NULL,
    code_verifier_ciphertext text NOT NULL,
    ip text,
    expires_at timestamp(3) without time zone NOT NULL,
    consumed_at timestamp(3) without time zone
);

--
-- Name: operator_case_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.operator_case_events (
    id uuid NOT NULL,
    case_id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    event_type character varying(48) NOT NULL,
    actor_type character varying(16) DEFAULT 'SYSTEM'::character varying NOT NULL,
    actor_user_id uuid,
    actor_email text,
    summary text NOT NULL,
    details_json jsonb
);

--
-- Name: operator_case_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.operator_case_links (
    id uuid NOT NULL,
    case_id uuid NOT NULL,
    link_type character varying(48) NOT NULL,
    target_id text,
    label_key character varying(96),
    label_text text,
    metadata jsonb,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: operator_cases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.operator_cases (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    attempt_id uuid,
    reconciliation_item_id uuid,
    kind public."OperatorCaseKind" NOT NULL,
    priority public."OperatorCasePriority" NOT NULL,
    sla_due_at timestamp(3) without time zone NOT NULL,
    state public."OperatorCaseState" DEFAULT 'OPEN'::public."OperatorCaseState" NOT NULL,
    assignee_user_id uuid,
    resolution_notes text,
    approval_request_id uuid,
    subject_key text,
    case_number integer NOT NULL,
    case_type character varying(64),
    source character varying(32),
    domain character varying(32),
    confidentiality character varying(16) DEFAULT 'NORMAL'::character varying NOT NULL,
    title_key character varying(96),
    title_params jsonb,
    title_text text,
    summary text,
    details_json jsonb,
    subject_type character varying(48),
    subject_id text,
    subject_label text,
    resolution_code character varying(48),
    resolution_summary text,
    resolved_at timestamp(3) without time zone,
    resolved_by_user_id uuid
);

--
-- Name: operator_cases_case_number_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.operator_cases_case_number_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: operator_cases_case_number_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.operator_cases_case_number_seq OWNED BY public.operator_cases.case_number;

--
-- Name: outbox_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.outbox_events (
    id bigint NOT NULL,
    topic character varying(64) NOT NULL,
    aggregate_type character varying(64) NOT NULL,
    aggregate_id character varying(64) NOT NULL,
    merchant_id uuid,
    payload_json jsonb NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    processed_at timestamp(3) with time zone,
    attempts integer DEFAULT 0 NOT NULL,
    last_error character varying(1000),
    parked_at timestamp(3) with time zone
)
WITH (fillfactor='80', autovacuum_vacuum_scale_factor='0.01', autovacuum_vacuum_threshold='200', autovacuum_vacuum_cost_delay='0');

--
-- Name: outbox_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.outbox_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: outbox_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.outbox_events_id_seq OWNED BY public.outbox_events.id;

--
-- Name: outbox_events_v2; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.outbox_events_v2 (
    id bigint NOT NULL,
    topic text NOT NULL,
    aggregate_type text NOT NULL,
    aggregate_id text NOT NULL,
    merchant_id uuid,
    payload_json jsonb NOT NULL,
    published_at timestamp(3) with time zone,
    attempts integer DEFAULT 0 NOT NULL,
    last_error text,
    next_retry_at timestamp(3) with time zone,
    parked_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (created_at);

--
-- Name: outbox_events_v2_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.outbox_events_v2_default (
    id bigint NOT NULL,
    topic text NOT NULL,
    aggregate_type text NOT NULL,
    aggregate_id text NOT NULL,
    merchant_id uuid,
    payload_json jsonb NOT NULL,
    published_at timestamp(3) with time zone,
    attempts integer DEFAULT 0 NOT NULL,
    last_error text,
    next_retry_at timestamp(3) with time zone,
    parked_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
WITH (autovacuum_vacuum_scale_factor='0.01', fillfactor='80');

--
-- Name: outbox_events_v2_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.outbox_events_v2 ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.outbox_events_v2_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: payment_attempt_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_attempt_details (
    attempt_id uuid NOT NULL,
    customer_fields_enc text,
    context_ciphertext text,
    user_agent text,
    client_ip_bidx bytea,
    client_ip_enc text,
    raw_customer_fields_enc text,
    phone_bidx bytea,
    phone_enc text,
    card_alias_bidx bytea,
    card_alias_enc text,
    device_fingerprint_bidx bytea,
    device_fingerprint_enc text,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    client_action jsonb,
    public_outputs jsonb,
    rail_metadata jsonb
);

--
-- Name: payment_attempts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_attempts (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    reference text NOT NULL,
    idempotency_key text,
    link_id uuid NOT NULL,
    attempt_group_id uuid NOT NULL,
    application_id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    rail_id uuid NOT NULL,
    route_id uuid NOT NULL,
    credential_set_id uuid NOT NULL,
    gateway_version_id uuid NOT NULL,
    commission_profile_id uuid NOT NULL,
    env public."GatewayEnvironmentType" NOT NULL,
    mode text NOT NULL,
    sub_mode text,
    status public."AttemptStatus" DEFAULT 'CREATED'::public."AttemptStatus" NOT NULL,
    substatus text,
    gateway_reference text,
    provider_reference text,
    network_reference text,
    requested_amount numeric(18,4) NOT NULL,
    surcharge_amount numeric(18,4) DEFAULT 0 NOT NULL,
    total_charged_amount numeric(18,4) NOT NULL,
    gateway_amount_wire text,
    settled_amount numeric(18,4),
    gateway_fee_amount numeric(18,4),
    platform_commission_amount numeric(18,4) DEFAULT 0 NOT NULL,
    net_merchant_amount numeric(18,4) DEFAULT 0 NOT NULL,
    fee_bearer public."FeeBearer" NOT NULL,
    settlement_target public."SettlementTarget" DEFAULT 'PLATFORM_CLEARING'::public."SettlementTarget" NOT NULL,
    currency character(3) NOT NULL,
    customer_fields_masked jsonb NOT NULL,
    public_outputs jsonb,
    context_ciphertext text NOT NULL,
    point_of_no_return boolean DEFAULT false NOT NULL,
    otp_attempts integer DEFAULT 0 NOT NULL,
    last_otp_sent_at timestamp(3) without time zone,
    client_ip text,
    user_agent text,
    expires_at timestamp(3) without time zone NOT NULL,
    grace_expires_at timestamp(3) without time zone NOT NULL,
    next_check_at timestamp(3) without time zone,
    ledger_entry_id uuid,
    terminal_at timestamp(3) without time zone,
    first_terminal_at timestamp(3) without time zone,
    first_unknown_at timestamp(3) without time zone,
    canonical_error text,
    wallet_id uuid,
    wallet_gl_account_id uuid,
    created_at_tz timestamp(3) with time zone,
    updated_at_tz timestamp(3) with time zone,
    terminal_at_tz timestamp(3) with time zone,
    otp_resend_attempts integer DEFAULT 0 NOT NULL,
    provider_source public."ProviderSource" NOT NULL,
    provider_environment public."ProviderEnvironment" NOT NULL,
    checkout_open_views text[] DEFAULT '{}'::text[] NOT NULL,
    checkout_closed_views text[] DEFAULT '{}'::text[] NOT NULL,
    checkout_abandon_at timestamp(3) without time zone
)
WITH (fillfactor='80', autovacuum_vacuum_scale_factor='0.01');

--
-- Name: payment_attempts_archive; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_attempts_archive (
    id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    application_id uuid,
    link_id uuid,
    gateway_id uuid,
    status text NOT NULL,
    currency text NOT NULL,
    requested_amount numeric(18,4) NOT NULL,
    total_charged_amount numeric(18,4) NOT NULL,
    created_at timestamp(3) with time zone NOT NULL,
    terminal_at timestamp(3) with time zone NOT NULL,
    archived_at timestamp(3) with time zone DEFAULT now() NOT NULL
)
PARTITION BY RANGE (terminal_at);

--
-- Name: payment_attempts_archive_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_attempts_archive_default (
    id uuid NOT NULL,
    merchant_id uuid NOT NULL,
    application_id uuid,
    link_id uuid,
    gateway_id uuid,
    status text NOT NULL,
    currency text NOT NULL,
    requested_amount numeric(18,4) NOT NULL,
    total_charged_amount numeric(18,4) NOT NULL,
    created_at timestamp(3) with time zone NOT NULL,
    terminal_at timestamp(3) with time zone NOT NULL,
    archived_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: payment_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_links (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    key text NOT NULL,
    application_id uuid NOT NULL,
    wallet_id uuid NOT NULL,
    amount numeric(18,4) NOT NULL,
    currency character(3) NOT NULL,
    fee_bearer public."FeeBearer" NOT NULL,
    split_ratio_json jsonb,
    infinite_use boolean DEFAULT false NOT NULL,
    use_count integer DEFAULT 1 NOT NULL,
    confirmed_count integer DEFAULT 0 NOT NULL,
    active_locked_count integer DEFAULT 0 NOT NULL,
    redirect_url text,
    rail_whitelist jsonb,
    state public."PaymentLinkState" DEFAULT 'PENDING'::public."PaymentLinkState" NOT NULL,
    expires_at timestamp(3) without time zone,
    env public."GatewayEnvironmentType" DEFAULT 'LIVE'::public."GatewayEnvironmentType" NOT NULL,
    title character varying(160),
    description text,
    CONSTRAINT payment_links_slot_reservation_invariant CHECK (((infinite_use = true) OR ((confirmed_count + active_locked_count) <= use_count)))
);

--
-- Name: platform_setting_secrets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.platform_setting_secrets (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    key text NOT NULL,
    scope text DEFAULT 'PLATFORM'::text NOT NULL,
    version integer NOT NULL,
    field text NOT NULL,
    ciphertext text NOT NULL
);

--
-- Name: platform_settings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.platform_settings (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    key text NOT NULL,
    scope text DEFAULT 'PLATFORM'::text NOT NULL,
    value_json jsonb NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    effective_from timestamp(3) without time zone NOT NULL,
    approval_request_id uuid,
    source text DEFAULT 'ADMIN'::text NOT NULL,
    scope_type text DEFAULT 'PLATFORM'::text NOT NULL,
    scope_id text DEFAULT ''::text NOT NULL,
    effective_to timestamp(3) with time zone
);

--
-- Name: poll_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.poll_policies (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    route_id uuid NOT NULL,
    first_after_seconds integer DEFAULT 5 NOT NULL,
    backoff_seconds jsonb NOT NULL,
    max_duration_seconds integer DEFAULT 900 NOT NULL,
    stop_on_states jsonb NOT NULL
);

--
-- Name: pos_screens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.pos_screens (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    pos_id uuid NOT NULL,
    screen_code text NOT NULL,
    auth_token_hash character(64) NOT NULL,
    realtime_room_id text,
    last_active_at timestamp(3) without time zone
);

--
-- Name: pos_terminals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.pos_terminals (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    application_id uuid NOT NULL,
    name text NOT NULL,
    location text,
    status public."PosStatus" DEFAULT 'ACTIVE'::public."PosStatus" NOT NULL
);

--
-- Name: rail_fields; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rail_fields (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    rail_id uuid NOT NULL,
    key text NOT NULL,
    type public."RailFieldType" NOT NULL,
    checksum public."ChecksumType" DEFAULT 'NONE'::public."ChecksumType" NOT NULL,
    label_ar text NOT NULL,
    label_en text NOT NULL,
    placeholder_ar text,
    placeholder_en text,
    regex text,
    min_length integer,
    max_length integer,
    min_val numeric(18,4),
    max_val numeric(18,4),
    options_json jsonb,
    required boolean DEFAULT true NOT NULL,
    order_index integer NOT NULL,
    sensitivity public."RailFieldSensitivity" DEFAULT 'NORMAL'::public."RailFieldSensitivity" NOT NULL,
    normalizer jsonb
);

--
-- Name: rail_routes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rail_routes (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    rail_id uuid NOT NULL,
    gateway_id uuid NOT NULL,
    credential_policy public."CredentialPolicy" NOT NULL,
    priority integer DEFAULT 0 NOT NULL,
    routing_strategy public."RoutingStrategy" DEFAULT 'EFFECTIVE_COST'::public."RoutingStrategy" NOT NULL,
    weight integer DEFAULT 100 NOT NULL,
    cost_model jsonb NOT NULL,
    mismatch_policy jsonb NOT NULL,
    min_amount numeric(18,4) DEFAULT 0 NOT NULL,
    max_amount numeric(18,4),
    daily_cap_amount numeric(18,4),
    status public."RouteStatus" DEFAULT 'ACTIVE'::public."RouteStatus" NOT NULL,
    health_state public."HealthState" DEFAULT 'HEALTHY'::public."HealthState" NOT NULL,
    maintenance_windows jsonb,
    scope jsonb NOT NULL,
    health_computed_state public."HealthState" DEFAULT 'HEALTHY'::public."HealthState" NOT NULL,
    health_computed_reason text,
    health_computed_at timestamp(3) without time zone,
    health_override_state public."HealthState",
    health_override_reason text,
    health_override_set_at timestamp(3) without time zone,
    health_override_set_by uuid,
    health_override_expires_at timestamp(3) without time zone,
    health_override_approval_id uuid,
    health_reason text,
    health_changed_at timestamp(3) without time zone,
    health_consecutive_failures integer DEFAULT 0 NOT NULL,
    health_probe_successes integer DEFAULT 0 NOT NULL,
    health_probe_failures integer DEFAULT 0 NOT NULL,
    health_last_probe_at timestamp(3) without time zone,
    health_next_probe_at timestamp(3) without time zone,
    provider_source public."ProviderSource" NOT NULL,
    provider_environment public."ProviderEnvironment" NOT NULL
);

--
-- Name: rails; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rails (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    code text NOT NULL,
    name_ar text NOT NULL,
    name_en text NOT NULL,
    logo_asset_id uuid,
    collection_mode public."CollectionMode" NOT NULL,
    sub_modes jsonb,
    currency character(3) DEFAULT 'LYD'::bpchar NOT NULL,
    min_amount numeric(18,4) DEFAULT 0 NOT NULL,
    max_amount numeric(18,4),
    display_order integer DEFAULT 0 NOT NULL,
    blocked boolean DEFAULT false NOT NULL,
    capabilities jsonb NOT NULL,
    refund_window_days integer,
    instructions_ar text,
    instructions_en text,
    help_guide_json jsonb,
    metadata jsonb
);

--
-- Name: reconciliation_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.reconciliation_items (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    run_id uuid NOT NULL,
    attempt_id uuid,
    our_reference text NOT NULL,
    provider_reference text NOT NULL,
    batch_reference text,
    statement_amount numeric(18,4) NOT NULL,
    statement_fee numeric(18,4) NOT NULL,
    result public."ReconciliationResult" NOT NULL,
    operator_case_id text,
    row_type text,
    currency character(3),
    gateway_id uuid,
    env character varying(16),
    credential_set_id uuid
);

--
-- Name: reconciliation_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.reconciliation_runs (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    statement_source_id uuid NOT NULL,
    window_start timestamp(3) without time zone NOT NULL,
    window_end timestamp(3) without time zone NOT NULL,
    file_hash character(64) NOT NULL,
    stats_json jsonb NOT NULL,
    file_name text,
    ingested_at timestamp(3) without time zone,
    storage_object_id uuid,
    currency character(3),
    auto_post boolean
);

--
-- Name: redirect_definitions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.redirect_definitions (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    route_id uuid NOT NULL,
    method public."RedirectMethod" NOT NULL,
    url_source_output text NOT NULL,
    form_fields_output text,
    target public."RedirectTarget" NOT NULL,
    return_method_expected public."ReturnMethod" NOT NULL,
    return_params_map jsonb NOT NULL
);

--
-- Name: refresh_token_families; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.refresh_token_families (
    id uuid DEFAULT uuidv7() NOT NULL,
    user_id uuid NOT NULL,
    active_token_id text NOT NULL,
    retired_token_ids jsonb DEFAULT '[]'::jsonb NOT NULL,
    device_hash text,
    revoked boolean DEFAULT false NOT NULL,
    expires_at timestamp(3) with time zone NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    mfa_completed boolean DEFAULT false NOT NULL,
    last_used_at timestamp(3) with time zone,
    user_agent text
);

--
-- Name: regulator_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.regulator_profiles (
    code text NOT NULL,
    name_json jsonb NOT NULL,
    status text DEFAULT 'PROVISIONAL'::text NOT NULL,
    report_types_json jsonb DEFAULT '[]'::jsonb NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: regulatory_report_outputs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.regulatory_report_outputs (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    report_id uuid NOT NULL,
    format public."ReportOutputFormat" NOT NULL,
    revision integer DEFAULT 1 NOT NULL,
    schema_id uuid,
    schema_version integer,
    content_ciphertext text,
    content_sha256 character(64) NOT NULL,
    payload_sha256 character(64),
    validation_status public."ReportOutputValidationStatus" DEFAULT 'NOT_GENERATED'::public."ReportOutputValidationStatus" NOT NULL,
    validation_errors_json jsonb,
    generated_at timestamp(3) without time zone,
    generated_by_user_id uuid,
    superseded_at timestamp(3) without time zone,
    submitted_at timestamp(3) without time zone,
    storage_object_id uuid
);

--
-- Name: regulatory_report_schemas; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.regulatory_report_schemas (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    authority text NOT NULL,
    report_type public."ReportingType" NOT NULL,
    report_code text DEFAULT ''::text NOT NULL,
    format public."ReportOutputFormat" NOT NULL,
    schema_code text NOT NULL,
    name text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    revision integer DEFAULT 1 NOT NULL,
    cloned_from_schema_id uuid,
    status public."RegulatorySchemaStatus" DEFAULT 'DRAFT'::public."RegulatorySchemaStatus" NOT NULL,
    definition_text text,
    definition_sha256 character(64),
    mapping_sha256 character(64),
    compiled_from_sha256 character(64),
    template_ciphertext text,
    template_sha256 character(64),
    compiled_definition_json jsonb NOT NULL,
    mapping_blueprint_json jsonb NOT NULL,
    sample_context_json jsonb,
    notes text,
    created_by_user_id uuid,
    approved_by_user_id uuid,
    approved_at timestamp(3) without time zone,
    approval_request_id uuid,
    seed_key text,
    template_binding_json jsonb,
    template_object_id uuid
);

--
-- Name: regulatory_reports; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.regulatory_reports (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    report_type public."ReportingType" NOT NULL,
    authority text NOT NULL,
    subject_type text NOT NULL,
    subject_id text NOT NULL,
    aml_case_id uuid,
    period_start timestamp(3) without time zone,
    period_end timestamp(3) without time zone,
    status public."RegulatoryReportStatus" DEFAULT 'DRAFT'::public."RegulatoryReportStatus" NOT NULL,
    payload_ciphertext text NOT NULL,
    payload_sha256 character(64) NOT NULL,
    submission_ref text,
    submitted_at timestamp(3) without time zone,
    confidential boolean DEFAULT true NOT NULL,
    approval_request_id uuid,
    due_at timestamp(3) without time zone,
    report_code text,
    period_key text,
    required_output_formats public."ReportOutputFormat"[] DEFAULT ARRAY[]::public."ReportOutputFormat"[] NOT NULL,
    filing_channel text,
    acknowledged_at timestamp(3) without time zone,
    rejection_reason text,
    supersedes_id uuid,
    corrected_from_report_id uuid
);

--
-- Name: regulatory_rule_schema_bindings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.regulatory_rule_schema_bindings (
    id uuid NOT NULL,
    rule_id uuid NOT NULL,
    format public."ReportOutputFormat" NOT NULL,
    schema_id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: regulatory_schema_default_bindings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.regulatory_schema_default_bindings (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    authority text NOT NULL,
    report_type public."ReportingType" NOT NULL,
    report_code text DEFAULT ''::text NOT NULL,
    format public."ReportOutputFormat" NOT NULL,
    schema_id uuid NOT NULL,
    updated_by_user_id uuid,
    approval_request_id uuid
);

--
-- Name: report_asset_bundle_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.report_asset_bundle_entries (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    bundle_id uuid NOT NULL,
    relative_path character varying(255) NOT NULL,
    mime_type character varying(127) NOT NULL,
    sha256 character(64) NOT NULL,
    byte_size integer NOT NULL,
    storage_object_id uuid,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    CONSTRAINT report_asset_bundle_entries_byte_size_check CHECK ((byte_size > 0))
);

--
-- Name: report_asset_bundles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.report_asset_bundles (
    id uuid NOT NULL,
    bundle_sha256 character(64) NOT NULL,
    storage_key text NOT NULL,
    total_bytes integer NOT NULL,
    file_count integer NOT NULL,
    manifest_json jsonb NOT NULL,
    uploaded_by_user_id uuid NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    storage_object_id uuid
);

--
-- Name: report_chrome_specs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.report_chrome_specs (
    id uuid NOT NULL,
    code character varying(64) NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    name character varying(120) NOT NULL,
    chrome_type public."ReportChromeType" NOT NULL,
    status public."ReportSpecStatus" DEFAULT 'DRAFT'::public."ReportSpecStatus" NOT NULL,
    is_default_global boolean DEFAULT false NOT NULL,
    supported_locales text[] DEFAULT ARRAY[]::text[] NOT NULL,
    spec_json jsonb NOT NULL,
    spec_sha256 character varying(64) NOT NULL,
    asset_bundle_id uuid,
    created_by_user_id uuid NOT NULL,
    published_by_user_id uuid,
    published_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    default_revoked_at timestamp(3) with time zone,
    default_revoked_reason character varying(64),
    engine_version character varying(32) DEFAULT '1.0.0'::character varying NOT NULL,
    spec_schema_version character varying(16) DEFAULT '1.0'::character varying NOT NULL,
    authoring_transcript_version character varying(16)
);

--
-- Name: report_definition_specs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.report_definition_specs (
    id uuid NOT NULL,
    code character varying(64) NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    category character varying(48) NOT NULL,
    audience_scope public."ReportAudienceScope" NOT NULL,
    status public."ReportSpecStatus" DEFAULT 'DRAFT'::public."ReportSpecStatus" NOT NULL,
    is_latest_published boolean DEFAULT false NOT NULL,
    supported_locales text[] DEFAULT ARRAY[]::text[] NOT NULL,
    default_locale character varying(16) DEFAULT 'en'::character varying NOT NULL,
    spec_json jsonb NOT NULL,
    spec_sha256 character varying(64) NOT NULL,
    verification_report_json jsonb NOT NULL,
    asset_bundle_id uuid,
    authority_mode public."ReportAuthorityMode" DEFAULT 'INFERRED_STRICT'::public."ReportAuthorityMode" NOT NULL,
    inferred_roles text[] DEFAULT ARRAY[]::text[] NOT NULL,
    inferred_authorities text[] DEFAULT ARRAY[]::text[] NOT NULL,
    conflict_status character varying(48) DEFAULT 'NONE'::character varying NOT NULL,
    requires_confidential_aml boolean DEFAULT false NOT NULL,
    override_allowed_roles text[] DEFAULT ARRAY[]::text[] NOT NULL,
    override_allowed_authorities text[] DEFAULT ARRAY[]::text[] NOT NULL,
    override_justification text,
    overridden_by_user_id uuid,
    overridden_at timestamp(3) with time zone,
    created_by_user_id uuid NOT NULL,
    published_by_user_id uuid,
    published_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    allow_confidential_aml_bypass boolean DEFAULT false NOT NULL,
    engine_version character varying(32) DEFAULT '1.0.0'::character varying NOT NULL,
    spec_schema_version character varying(16) DEFAULT '1.0'::character varying NOT NULL,
    authoring_transcript_version character varying(16)
);

--
-- Name: report_execution_audit; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.report_execution_audit (
    id uuid NOT NULL,
    report_spec_id uuid NOT NULL,
    report_code character varying(64) NOT NULL,
    report_version integer NOT NULL,
    actor_user_id uuid NOT NULL,
    actor_role character varying(48) NOT NULL,
    selected_locale character varying(16) NOT NULL,
    scoped_merchant_id uuid,
    inputs_redacted_json jsonb NOT NULL,
    row_count_total integer NOT NULL,
    duration_ms integer NOT NULL,
    served_by_node character varying(64) NOT NULL,
    verification_sha256 character varying(64) NOT NULL,
    render_target character varying(32) DEFAULT 'CLIENT_PAGED_VECTOR'::character varying NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    engine_version character varying(32) DEFAULT '1.0.0'::character varying NOT NULL,
    spec_schema_version character varying(16) DEFAULT '1.0'::character varying NOT NULL,
    checklist_json jsonb
);

--
-- Name: reporting_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.reporting_rules (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    authority character varying(64) DEFAULT 'CBL'::character varying NOT NULL,
    report_type public."ReportingType" NOT NULL,
    threshold_amount numeric(18,4),
    window_seconds integer,
    currency character(3) DEFAULT 'LYD'::bpchar NOT NULL,
    conditions jsonb NOT NULL,
    source_reference text,
    status public."ReportingRuleStatus" DEFAULT 'PROVISIONAL'::public."ReportingRuleStatus" NOT NULL,
    effective_from timestamp(3) without time zone NOT NULL,
    effective_to timestamp(3) without time zone,
    approval_request_id uuid,
    required_output_formats public."ReportOutputFormat"[] DEFAULT ARRAY[]::public."ReportOutputFormat"[] NOT NULL,
    primary_output_format public."ReportOutputFormat"
);

--
-- Name: retention_allowlist; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.retention_allowlist (
    table_name text NOT NULL,
    time_column name NOT NULL,
    enabled boolean DEFAULT true NOT NULL
);

--
-- Name: retention_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.retention_runs (
    id bigint NOT NULL,
    ran_at timestamp with time zone DEFAULT now() NOT NULL,
    table_name text NOT NULL,
    cutoff timestamp with time zone NOT NULL,
    requested_limit integer NOT NULL,
    deleted bigint NOT NULL,
    caller name DEFAULT SESSION_USER NOT NULL,
    ok boolean DEFAULT true NOT NULL,
    error text
);

--
-- Name: retention_runs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.retention_runs ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.retention_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

--
-- Name: retry_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.retry_policies (
    name text NOT NULL,
    delays_ms integer[] NOT NULL,
    jitter_pct smallint DEFAULT 10 NOT NULL,
    max_attempts integer NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: rm_ledger_daily_balances; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rm_ledger_daily_balances (
    balance_date date NOT NULL,
    gl_account_id uuid NOT NULL,
    currency text NOT NULL,
    debit_total numeric(18,4) DEFAULT 0 NOT NULL,
    credit_total numeric(18,4) DEFAULT 0 NOT NULL,
    net_balance numeric(18,4) DEFAULT 0 NOT NULL,
    line_count bigint DEFAULT 0 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    shard_id smallint DEFAULT 0 NOT NULL,
    CONSTRAINT rm_ledger_daily_balances_shard_id_range CHECK (((shard_id >= 0) AND (shard_id < 256)))
);

--
-- Name: rm_ledger_daily_balances_summary; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.rm_ledger_daily_balances_summary AS
 SELECT balance_date,
    gl_account_id,
    currency,
    sum(debit_total) AS debit_total,
    sum(credit_total) AS credit_total,
    sum(net_balance) AS net_balance,
    (sum(line_count))::bigint AS line_count,
    max(updated_at) AS updated_at
   FROM public.rm_ledger_daily_balances
  GROUP BY balance_date, gl_account_id, currency;

--
-- Name: rm_merchant_daily_stats; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rm_merchant_daily_stats (
    merchant_id uuid NOT NULL,
    day date NOT NULL,
    currency character(3) NOT NULL,
    attempt_count integer DEFAULT 0 NOT NULL,
    success_count integer DEFAULT 0 NOT NULL,
    failure_count integer DEFAULT 0 NOT NULL,
    gross_amount numeric(18,4) DEFAULT 0 NOT NULL,
    net_amount numeric(18,4) DEFAULT 0 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    success_amount numeric(18,4) DEFAULT 0 NOT NULL,
    success_net_amount numeric(18,4) DEFAULT 0 NOT NULL
);

--
-- Name: rm_route_daily_volumes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rm_route_daily_volumes (
    route_id uuid NOT NULL,
    day date NOT NULL,
    currency character(3) NOT NULL,
    attempt_count integer DEFAULT 0 NOT NULL,
    success_count integer DEFAULT 0 NOT NULL,
    volume_amount numeric(18,4) DEFAULT 0 NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: route_health_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.route_health_events (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    route_id uuid NOT NULL,
    from_state public."HealthState",
    to_state public."HealthState" NOT NULL,
    source public."RouteHealthEventSource" NOT NULL,
    reason text,
    evidence_json jsonb,
    actor_user_id uuid,
    approval_request_id uuid
);

--
-- Name: route_health_probes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.route_health_probes (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    route_id uuid NOT NULL,
    credential_set_id uuid,
    gateway_version_id uuid,
    method public."RouteHealthProbeMethod" NOT NULL,
    status public."RouteHealthProbeStatus" NOT NULL,
    reason text,
    http_status integer,
    latency_ms integer
);

--
-- Name: sandbox_sync_audits; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sandbox_sync_audits (
    id text NOT NULL,
    sync_type character varying(48) NOT NULL,
    merchant_id uuid,
    actor_id uuid,
    actor_role character varying(32),
    blueprint_revision integer DEFAULT 0 NOT NULL,
    summary_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    created_at timestamp(3) without time zone DEFAULT now() NOT NULL
);

--
-- Name: schema_versions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.schema_versions (
    id integer DEFAULT 1 NOT NULL,
    version integer NOT NULL,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: session_revocations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.session_revocations (
    jti text NOT NULL,
    expires_at timestamp(3) with time zone NOT NULL,
    created_at timestamp(3) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

--
-- Name: session_signing_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.session_signing_keys (
    kid text NOT NULL,
    algorithm text DEFAULT 'EdDSA'::text NOT NULL,
    public_jwk jsonb NOT NULL,
    active boolean DEFAULT true NOT NULL,
    expires_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: sla_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sla_policies (
    domain text NOT NULL,
    severity_or_priority text NOT NULL,
    hours integer NOT NULL,
    business_hours boolean DEFAULT true NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: statement_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.statement_sources (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_id uuid NOT NULL,
    type public."StatementSourceType" NOT NULL,
    schedule_cron text,
    parser_config jsonb NOT NULL,
    settlement_lag_days integer DEFAULT 0 NOT NULL,
    dedupe_key_template text,
    currency character(3),
    env character varying(16),
    credential_set_id uuid
);

--
-- Name: status_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.status_rules (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    gateway_version_id uuid NOT NULL,
    phase text NOT NULL,
    order_index integer NOT NULL,
    selector text NOT NULL,
    op public."StatusRuleOp" NOT NULL,
    value_json jsonb NOT NULL,
    canonical_status public."CanonicalStatus" NOT NULL,
    canonical_substatus text,
    canonical_error text
);

--
-- Name: step_outputs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.step_outputs (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    step_id uuid NOT NULL,
    name text NOT NULL,
    selector text,
    transforms jsonb NOT NULL,
    store_as public."StepOutputStoreAs" NOT NULL,
    required boolean DEFAULT false NOT NULL
);

--
-- Name: step_parameters; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.step_parameters (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    step_id uuid NOT NULL,
    place public."StepParameterPlace" NOT NULL,
    key text NOT NULL,
    source public."StepParameterSource" NOT NULL,
    selector text,
    constant_value text,
    crypto_profile_id uuid,
    transforms jsonb NOT NULL
);

--
-- Name: storage_object_access_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.storage_object_access_logs (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    object_id uuid NOT NULL,
    actor_type character varying(32) NOT NULL,
    actor_id character varying(128) NOT NULL,
    action character varying(48) NOT NULL,
    allowed boolean NOT NULL,
    denial_reason character varying(255),
    holder_type character varying(64),
    holder_id character varying(128),
    ip_address character varying(64),
    request_id character varying(128),
    bytes_served bigint,
    occurred_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    execution_plane character varying(16) NOT NULL,
    CONSTRAINT storage_object_access_logs_execution_plane_check CHECK (((execution_plane)::text = ANY ((ARRAY['LIVE'::character varying, 'SANDBOX'::character varying])::text[])))
);

--
-- Name: storage_object_locks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.storage_object_locks (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    object_id uuid NOT NULL,
    holder_type character varying(64) NOT NULL,
    holder_id character varying(128) NOT NULL,
    retention_floor_until timestamp(3) with time zone,
    acquired_by_actor_id character varying(128) NOT NULL,
    acquired_reason character varying(255) NOT NULL,
    acquired_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    released_at timestamp(3) with time zone,
    released_by_actor_id character varying(128),
    release_reason character varying(255),
    execution_plane character varying(16) NOT NULL,
    CONSTRAINT storage_object_locks_execution_plane_check CHECK (((execution_plane)::text = ANY ((ARRAY['LIVE'::character varying, 'SANDBOX'::character varying])::text[])))
);

--
-- Name: storage_objects; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.storage_objects (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    bucket public."StorageBucketTier" DEFAULT 'HOT'::public."StorageBucketTier" NOT NULL,
    namespace public."StorageNamespace" NOT NULL,
    storage_key character varying(512) NOT NULL,
    status public."StorageObjectStatus" DEFAULT 'STAGING'::public."StorageObjectStatus" NOT NULL,
    sha256_hex character(64) NOT NULL,
    byte_size bigint NOT NULL,
    chunk_size_bytes integer DEFAULT 65536 NOT NULL,
    chunk_count integer NOT NULL,
    detected_mime_type character varying(127) NOT NULL,
    original_filename character varying(255),
    kek_key_version integer DEFAULT 1 NOT NULL,
    wrapped_dek bytea NOT NULL,
    dek_nonce bytea NOT NULL,
    stream_nonce_prefix bytea NOT NULL,
    owner_merchant_id uuid,
    uploaded_by_actor_type character varying(32) NOT NULL,
    uploaded_by_actor_id character varying(128) NOT NULL,
    required_authority character varying(128) NOT NULL,
    confidentiality_tier character varying(32) DEFAULT 'CONFIDENTIAL'::character varying NOT NULL,
    retain_until timestamp(3) with time zone,
    legal_hold boolean DEFAULT false NOT NULL,
    legal_hold_reason character varying(512),
    legal_hold_by_admin_id uuid,
    legal_hold_placed_at timestamp(3) with time zone,
    gc_eligible_at timestamp(3) with time zone,
    av_scan_status public."StorageAvScanStatus" DEFAULT 'PENDING'::public."StorageAvScanStatus" NOT NULL,
    av_scanned_at timestamp(3) with time zone,
    av_signature character varying(255),
    last_scrubbed_at timestamp(3) with time zone,
    scrub_error_count integer DEFAULT 0 NOT NULL,
    metadata jsonb DEFAULT '{}'::jsonb,
    staging_expires_at timestamp(3) with time zone NOT NULL,
    activated_at timestamp(3) with time zone,
    purged_at timestamp(3) with time zone,
    created_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    gc_claim_token uuid,
    gc_claimed_at timestamp(3) with time zone,
    execution_plane character varying(16) NOT NULL,
    CONSTRAINT storage_objects_byte_size_check CHECK ((byte_size > 0)),
    CONSTRAINT storage_objects_chunk_count_check CHECK ((chunk_count >= 1)),
    CONSTRAINT storage_objects_chunk_size_bytes_check CHECK ((chunk_size_bytes >= 4096)),
    CONSTRAINT storage_objects_execution_plane_check CHECK (((execution_plane)::text = ANY ((ARRAY['LIVE'::character varying, 'SANDBOX'::character varying])::text[])))
);

--
-- Name: system_execution_plane; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.system_execution_plane (
    id integer NOT NULL,
    plane character varying(16) NOT NULL,
    allow_fake_rails boolean DEFAULT false NOT NULL,
    live_sync_revision integer DEFAULT 0 NOT NULL,
    last_synced_from_live timestamp(3) without time zone,
    updated_at timestamp(3) without time zone DEFAULT now() NOT NULL,
    allow_official_sandbox_on_live boolean DEFAULT false NOT NULL,
    CONSTRAINT system_execution_plane_id_check CHECK ((id = 1)),
    CONSTRAINT system_execution_plane_plane_check CHECK (((plane)::text = ANY ((ARRAY['LIVE'::character varying, 'SANDBOX'::character varying])::text[])))
);

--
-- Name: system_execution_plane_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.system_execution_plane_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

--
-- Name: system_execution_plane_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.system_execution_plane_id_seq OWNED BY public.system_execution_plane.id;

--
-- Name: user_access_roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_access_roles (
    user_id uuid NOT NULL,
    role_id uuid NOT NULL,
    assigned_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    assigned_by uuid
);

--
-- Name: user_identities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_identities (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    user_id uuid NOT NULL,
    kind public."IdentityKind" NOT NULL,
    identifier_normalized text NOT NULL,
    provider_subject text,
    verified_at timestamp(3) without time zone,
    is_primary boolean DEFAULT false NOT NULL,
    last_used_at timestamp(3) without time zone
);

--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid,
    email text NOT NULL,
    phone text,
    password_hash text,
    role public."UserRole" NOT NULL,
    authorities_map jsonb NOT NULL,
    app_scope_ids jsonb,
    is_maker boolean DEFAULT false NOT NULL,
    is_checker boolean DEFAULT false NOT NULL,
    mfa_required boolean DEFAULT true NOT NULL,
    mfa_secret_ciphertext text,
    invitation_token_hash character(64),
    invitation_expires_at timestamp(3) without time zone,
    invited_by uuid,
    status public."UserStatus" DEFAULT 'INVITED'::public."UserStatus" NOT NULL,
    academy_progress_json jsonb,
    sessions_invalid_before timestamp(3) with time zone,
    email_bidx bytea,
    email_enc text,
    phone_bidx bytea,
    phone_enc text,
    last_activity_at timestamp(3) with time zone,
    direct_authorities jsonb DEFAULT '[]'::jsonb NOT NULL,
    denied_authorities jsonb DEFAULT '[]'::jsonb NOT NULL
);

--
-- Name: velocity_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.velocity_rules (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    scope_type public."VelocityScopeType" NOT NULL,
    scope_value text,
    window_seconds integer NOT NULL,
    max_count integer NOT NULL,
    max_amount numeric(18,4),
    action public."VelocityAction" NOT NULL,
    active boolean DEFAULT true NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    effective_from timestamp(3) without time zone NOT NULL,
    effective_to timestamp(3) without time zone,
    approval_request_id uuid
);

--
-- Name: wallets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.wallets (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    merchant_id uuid NOT NULL,
    gl_account_id uuid NOT NULL,
    currency character(3) DEFAULT 'LYD'::bpchar NOT NULL,
    status public."WalletStatus" DEFAULT 'PENDING'::public."WalletStatus" NOT NULL,
    name character varying(120)
);

--
-- Name: webhook_delivery_attempts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.webhook_delivery_attempts (
    id uuid DEFAULT uuidv7() NOT NULL,
    delivery_id uuid NOT NULL,
    attempt_no integer NOT NULL,
    started_at timestamp(3) with time zone DEFAULT now() NOT NULL,
    duration_ms integer DEFAULT 0 NOT NULL,
    status_code integer,
    error_class text,
    response_snippet_enc text,
    request_id text,
    error_message text
);

--
-- Name: widget_definitions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.widget_definitions (
    id uuid NOT NULL,
    created_at timestamp(3) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp(3) without time zone DEFAULT (now() AT TIME ZONE 'UTC'::text) NOT NULL,
    route_id uuid NOT NULL,
    kind public."WidgetKind" NOT NULL,
    sdk_driver text,
    script_urls jsonb NOT NULL,
    script_sri_hashes jsonb NOT NULL,
    config_template jsonb NOT NULL,
    callbacks_map jsonb NOT NULL,
    allowed_origins jsonb NOT NULL,
    iframe_sandbox_attrs jsonb NOT NULL,
    csp_additions text
);

--
-- Name: worker_controls; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.worker_controls (
    name text NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    interval_ms integer NOT NULL,
    batch_size integer DEFAULT 100 NOT NULL,
    concurrency integer DEFAULT 1 NOT NULL,
    dry_run boolean DEFAULT false NOT NULL,
    paused_until timestamp(3) with time zone,
    version integer DEFAULT 1 NOT NULL,
    updated_by uuid,
    approval_request_id uuid,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: worker_cursors; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.worker_cursors (
    name character varying(96) NOT NULL,
    cursor_value text,
    updated_at timestamp(3) with time zone DEFAULT now() NOT NULL
);

--
-- Name: audit_outbox_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_outbox_v2 ATTACH PARTITION public.audit_outbox_v2_default DEFAULT;

--
-- Name: background_jobs_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.background_jobs_v2 ATTACH PARTITION public.background_jobs_v2_default DEFAULT;

--
-- Name: inbound_events_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events_v2 ATTACH PARTITION public.inbound_events_v2_default DEFAULT;

--
-- Name: journal_lines_2023_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_01 FOR VALUES FROM ('2023-01-01 00:00:00') TO ('2023-02-01 00:00:00');

--
-- Name: journal_lines_2023_02; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_02 FOR VALUES FROM ('2023-02-01 00:00:00') TO ('2023-03-01 00:00:00');

--
-- Name: journal_lines_2023_03; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_03 FOR VALUES FROM ('2023-03-01 00:00:00') TO ('2023-04-01 00:00:00');

--
-- Name: journal_lines_2023_04; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_04 FOR VALUES FROM ('2023-04-01 00:00:00') TO ('2023-05-01 00:00:00');

--
-- Name: journal_lines_2023_05; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_05 FOR VALUES FROM ('2023-05-01 00:00:00') TO ('2023-06-01 00:00:00');

--
-- Name: journal_lines_2023_06; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_06 FOR VALUES FROM ('2023-06-01 00:00:00') TO ('2023-07-01 00:00:00');

--
-- Name: journal_lines_2023_07; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_07 FOR VALUES FROM ('2023-07-01 00:00:00') TO ('2023-08-01 00:00:00');

--
-- Name: journal_lines_2023_08; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_08 FOR VALUES FROM ('2023-08-01 00:00:00') TO ('2023-09-01 00:00:00');

--
-- Name: journal_lines_2023_09; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_09 FOR VALUES FROM ('2023-09-01 00:00:00') TO ('2023-10-01 00:00:00');

--
-- Name: journal_lines_2023_10; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_10 FOR VALUES FROM ('2023-10-01 00:00:00') TO ('2023-11-01 00:00:00');

--
-- Name: journal_lines_2023_11; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_11 FOR VALUES FROM ('2023-11-01 00:00:00') TO ('2023-12-01 00:00:00');

--
-- Name: journal_lines_2023_12; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2023_12 FOR VALUES FROM ('2023-12-01 00:00:00') TO ('2024-01-01 00:00:00');

--
-- Name: journal_lines_2024_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_01 FOR VALUES FROM ('2024-01-01 00:00:00') TO ('2024-02-01 00:00:00');

--
-- Name: journal_lines_2024_02; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_02 FOR VALUES FROM ('2024-02-01 00:00:00') TO ('2024-03-01 00:00:00');

--
-- Name: journal_lines_2024_03; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_03 FOR VALUES FROM ('2024-03-01 00:00:00') TO ('2024-04-01 00:00:00');

--
-- Name: journal_lines_2024_04; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_04 FOR VALUES FROM ('2024-04-01 00:00:00') TO ('2024-05-01 00:00:00');

--
-- Name: journal_lines_2024_05; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_05 FOR VALUES FROM ('2024-05-01 00:00:00') TO ('2024-06-01 00:00:00');

--
-- Name: journal_lines_2024_06; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_06 FOR VALUES FROM ('2024-06-01 00:00:00') TO ('2024-07-01 00:00:00');

--
-- Name: journal_lines_2024_07; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_07 FOR VALUES FROM ('2024-07-01 00:00:00') TO ('2024-08-01 00:00:00');

--
-- Name: journal_lines_2024_08; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_08 FOR VALUES FROM ('2024-08-01 00:00:00') TO ('2024-09-01 00:00:00');

--
-- Name: journal_lines_2024_09; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_09 FOR VALUES FROM ('2024-09-01 00:00:00') TO ('2024-10-01 00:00:00');

--
-- Name: journal_lines_2024_10; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_10 FOR VALUES FROM ('2024-10-01 00:00:00') TO ('2024-11-01 00:00:00');

--
-- Name: journal_lines_2024_11; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_11 FOR VALUES FROM ('2024-11-01 00:00:00') TO ('2024-12-01 00:00:00');

--
-- Name: journal_lines_2024_12; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2024_12 FOR VALUES FROM ('2024-12-01 00:00:00') TO ('2025-01-01 00:00:00');

--
-- Name: journal_lines_2025_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_01 FOR VALUES FROM ('2025-01-01 00:00:00') TO ('2025-02-01 00:00:00');

--
-- Name: journal_lines_2025_02; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_02 FOR VALUES FROM ('2025-02-01 00:00:00') TO ('2025-03-01 00:00:00');

--
-- Name: journal_lines_2025_03; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_03 FOR VALUES FROM ('2025-03-01 00:00:00') TO ('2025-04-01 00:00:00');

--
-- Name: journal_lines_2025_04; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_04 FOR VALUES FROM ('2025-04-01 00:00:00') TO ('2025-05-01 00:00:00');

--
-- Name: journal_lines_2025_05; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_05 FOR VALUES FROM ('2025-05-01 00:00:00') TO ('2025-06-01 00:00:00');

--
-- Name: journal_lines_2025_06; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_06 FOR VALUES FROM ('2025-06-01 00:00:00') TO ('2025-07-01 00:00:00');

--
-- Name: journal_lines_2025_07; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_07 FOR VALUES FROM ('2025-07-01 00:00:00') TO ('2025-08-01 00:00:00');

--
-- Name: journal_lines_2025_08; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_08 FOR VALUES FROM ('2025-08-01 00:00:00') TO ('2025-09-01 00:00:00');

--
-- Name: journal_lines_2025_09; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_09 FOR VALUES FROM ('2025-09-01 00:00:00') TO ('2025-10-01 00:00:00');

--
-- Name: journal_lines_2025_10; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_10 FOR VALUES FROM ('2025-10-01 00:00:00') TO ('2025-11-01 00:00:00');

--
-- Name: journal_lines_2025_11; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_11 FOR VALUES FROM ('2025-11-01 00:00:00') TO ('2025-12-01 00:00:00');

--
-- Name: journal_lines_2025_12; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2025_12 FOR VALUES FROM ('2025-12-01 00:00:00') TO ('2026-01-01 00:00:00');

--
-- Name: journal_lines_2026_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_01 FOR VALUES FROM ('2026-01-01 00:00:00') TO ('2026-02-01 00:00:00');

--
-- Name: journal_lines_2026_02; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_02 FOR VALUES FROM ('2026-02-01 00:00:00') TO ('2026-03-01 00:00:00');

--
-- Name: journal_lines_2026_03; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_03 FOR VALUES FROM ('2026-03-01 00:00:00') TO ('2026-04-01 00:00:00');

--
-- Name: journal_lines_2026_04; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_04 FOR VALUES FROM ('2026-04-01 00:00:00') TO ('2026-05-01 00:00:00');

--
-- Name: journal_lines_2026_05; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_05 FOR VALUES FROM ('2026-05-01 00:00:00') TO ('2026-06-01 00:00:00');

--
-- Name: journal_lines_2026_06; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_06 FOR VALUES FROM ('2026-06-01 00:00:00') TO ('2026-07-01 00:00:00');

--
-- Name: journal_lines_2026_07; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_07 FOR VALUES FROM ('2026-07-01 00:00:00') TO ('2026-08-01 00:00:00');

--
-- Name: journal_lines_2026_08; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_08 FOR VALUES FROM ('2026-08-01 00:00:00') TO ('2026-09-01 00:00:00');

--
-- Name: journal_lines_2026_09; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_09 FOR VALUES FROM ('2026-09-01 00:00:00') TO ('2026-10-01 00:00:00');

--
-- Name: journal_lines_2026_10; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_10 FOR VALUES FROM ('2026-10-01 00:00:00') TO ('2026-11-01 00:00:00');

--
-- Name: journal_lines_2026_11; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_11 FOR VALUES FROM ('2026-11-01 00:00:00') TO ('2026-12-01 00:00:00');

--
-- Name: journal_lines_2026_12; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2026_12 FOR VALUES FROM ('2026-12-01 00:00:00') TO ('2027-01-01 00:00:00');

--
-- Name: journal_lines_2027_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_01 FOR VALUES FROM ('2027-01-01 00:00:00') TO ('2027-02-01 00:00:00');

--
-- Name: journal_lines_2027_02; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_02 FOR VALUES FROM ('2027-02-01 00:00:00') TO ('2027-03-01 00:00:00');

--
-- Name: journal_lines_2027_03; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_03 FOR VALUES FROM ('2027-03-01 00:00:00') TO ('2027-04-01 00:00:00');

--
-- Name: journal_lines_2027_04; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_04 FOR VALUES FROM ('2027-04-01 00:00:00') TO ('2027-05-01 00:00:00');

--
-- Name: journal_lines_2027_05; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_05 FOR VALUES FROM ('2027-05-01 00:00:00') TO ('2027-06-01 00:00:00');

--
-- Name: journal_lines_2027_06; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_06 FOR VALUES FROM ('2027-06-01 00:00:00') TO ('2027-07-01 00:00:00');

--
-- Name: journal_lines_2027_07; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_07 FOR VALUES FROM ('2027-07-01 00:00:00') TO ('2027-08-01 00:00:00');

--
-- Name: journal_lines_2027_08; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_08 FOR VALUES FROM ('2027-08-01 00:00:00') TO ('2027-09-01 00:00:00');

--
-- Name: journal_lines_2027_09; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_09 FOR VALUES FROM ('2027-09-01 00:00:00') TO ('2027-10-01 00:00:00');

--
-- Name: journal_lines_2027_10; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_10 FOR VALUES FROM ('2027-10-01 00:00:00') TO ('2027-11-01 00:00:00');

--
-- Name: journal_lines_2027_11; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_11 FOR VALUES FROM ('2027-11-01 00:00:00') TO ('2027-12-01 00:00:00');

--
-- Name: journal_lines_2027_12; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2027_12 FOR VALUES FROM ('2027-12-01 00:00:00') TO ('2028-01-01 00:00:00');

--
-- Name: journal_lines_2028_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_01 FOR VALUES FROM ('2028-01-01 00:00:00') TO ('2028-02-01 00:00:00');

--
-- Name: journal_lines_2028_02; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_02 FOR VALUES FROM ('2028-02-01 00:00:00') TO ('2028-03-01 00:00:00');

--
-- Name: journal_lines_2028_03; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_03 FOR VALUES FROM ('2028-03-01 00:00:00') TO ('2028-04-01 00:00:00');

--
-- Name: journal_lines_2028_04; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_04 FOR VALUES FROM ('2028-04-01 00:00:00') TO ('2028-05-01 00:00:00');

--
-- Name: journal_lines_2028_05; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_05 FOR VALUES FROM ('2028-05-01 00:00:00') TO ('2028-06-01 00:00:00');

--
-- Name: journal_lines_2028_06; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_06 FOR VALUES FROM ('2028-06-01 00:00:00') TO ('2028-07-01 00:00:00');

--
-- Name: journal_lines_2028_07; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_07 FOR VALUES FROM ('2028-07-01 00:00:00') TO ('2028-08-01 00:00:00');

--
-- Name: journal_lines_2028_08; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_08 FOR VALUES FROM ('2028-08-01 00:00:00') TO ('2028-09-01 00:00:00');

--
-- Name: journal_lines_2028_09; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_09 FOR VALUES FROM ('2028-09-01 00:00:00') TO ('2028-10-01 00:00:00');

--
-- Name: journal_lines_2028_10; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_10 FOR VALUES FROM ('2028-10-01 00:00:00') TO ('2028-11-01 00:00:00');

--
-- Name: journal_lines_2028_11; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_2028_11 FOR VALUES FROM ('2028-11-01 00:00:00') TO ('2028-12-01 00:00:00');

--
-- Name: journal_lines_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines ATTACH PARTITION public.journal_lines_default DEFAULT;

--
-- Name: journal_lines_v2_2026_12; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2 ATTACH PARTITION public.journal_lines_v2_2026_12 FOR VALUES FROM ('2026-12-01 02:00:00+02') TO ('2027-01-01 02:00:00+02');

--
-- Name: journal_lines_v2_2027_01; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2 ATTACH PARTITION public.journal_lines_v2_2027_01 FOR VALUES FROM ('2027-01-01 02:00:00+02') TO ('2027-02-01 02:00:00+02');

--
-- Name: journal_lines_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2 ATTACH PARTITION public.journal_lines_v2_default DEFAULT;

--
-- Name: merchant_events_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_events ATTACH PARTITION public.merchant_events_default DEFAULT;

--
-- Name: merchant_webhook_deliveries_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_deliveries_v2 ATTACH PARTITION public.merchant_webhook_deliveries_v2_default DEFAULT;

--
-- Name: notifications_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notifications_v2 ATTACH PARTITION public.notifications_v2_default DEFAULT;

--
-- Name: outbox_events_v2_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.outbox_events_v2 ATTACH PARTITION public.outbox_events_v2_default DEFAULT;

--
-- Name: payment_attempts_archive_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts_archive ATTACH PARTITION public.payment_attempts_archive_default DEFAULT;

--
-- Name: operator_cases case_number; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases ALTER COLUMN case_number SET DEFAULT nextval('public.operator_cases_case_number_seq'::regclass);

--
-- Name: outbox_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.outbox_events ALTER COLUMN id SET DEFAULT nextval('public.outbox_events_id_seq'::regclass);

--
-- Name: system_execution_plane id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.system_execution_plane ALTER COLUMN id SET DEFAULT nextval('public.system_execution_plane_id_seq'::regclass);

--
-- Name: _prisma_migrations _prisma_migrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public._prisma_migrations
    ADD CONSTRAINT _prisma_migrations_pkey PRIMARY KEY (id);

--
-- Name: academy_certificates academy_certificates_display_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.academy_certificates
    ADD CONSTRAINT academy_certificates_display_id_key UNIQUE (display_id);

--
-- Name: academy_certificates academy_certificates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.academy_certificates
    ADD CONSTRAINT academy_certificates_pkey PRIMARY KEY (id);

--
-- Name: academy_certificates academy_certificates_public_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.academy_certificates
    ADD CONSTRAINT academy_certificates_public_id_key UNIQUE (public_id);

--
-- Name: access_role_authorities access_role_authorities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_role_authorities
    ADD CONSTRAINT access_role_authorities_pkey PRIMARY KEY (role_id, authority_key);

--
-- Name: access_roles access_roles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_roles
    ADD CONSTRAINT access_roles_pkey PRIMARY KEY (id);

--
-- Name: access_token_ips access_token_ips_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_token_ips
    ADD CONSTRAINT access_token_ips_pkey PRIMARY KEY (id);

--
-- Name: access_tokens access_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_tokens
    ADD CONSTRAINT access_tokens_pkey PRIMARY KEY (id);

--
-- Name: adjustments adjustments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_pkey PRIMARY KEY (id);

--
-- Name: aml_case_evidence aml_case_evidence_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_case_evidence
    ADD CONSTRAINT aml_case_evidence_pkey PRIMARY KEY (id);

--
-- Name: aml_cases aml_cases_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_cases
    ADD CONSTRAINT aml_cases_pkey PRIMARY KEY (id);

--
-- Name: aml_policies aml_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_policies
    ADD CONSTRAINT aml_policies_pkey PRIMARY KEY (rule_code, version);

--
-- Name: aml_rules aml_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_rules
    ADD CONSTRAINT aml_rules_pkey PRIMARY KEY (id);

--
-- Name: aml_screening_matches aml_screening_matches_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_screening_matches
    ADD CONSTRAINT aml_screening_matches_pkey PRIMARY KEY (id);

--
-- Name: aml_screenings aml_screenings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_screenings
    ADD CONSTRAINT aml_screenings_pkey PRIMARY KEY (id);

--
-- Name: applications applications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.applications
    ADD CONSTRAINT applications_pkey PRIMARY KEY (id);

--
-- Name: approval_policies approval_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.approval_policies
    ADD CONSTRAINT approval_policies_pkey PRIMARY KEY (subject_type);

--
-- Name: approval_requests approval_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.approval_requests
    ADD CONSTRAINT approval_requests_pkey PRIMARY KEY (id);

--
-- Name: assets assets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.assets
    ADD CONSTRAINT assets_pkey PRIMARY KEY (id);

--
-- Name: attempt_groups attempt_groups_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.attempt_groups
    ADD CONSTRAINT attempt_groups_pkey PRIMARY KEY (id);

--
-- Name: attempt_step_logs attempt_step_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.attempt_step_logs
    ADD CONSTRAINT attempt_step_logs_pkey PRIMARY KEY (id);

--
-- Name: audit_chain_anchors audit_chain_anchors_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_chain_anchors
    ADD CONSTRAINT audit_chain_anchors_pkey PRIMARY KEY (id);

--
-- Name: audit_log audit_log_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_log
    ADD CONSTRAINT audit_log_pkey PRIMARY KEY (id);

--
-- Name: audit_outbox audit_outbox_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_outbox
    ADD CONSTRAINT audit_outbox_pkey PRIMARY KEY (id);

--
-- Name: audit_outbox_v2 audit_outbox_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_outbox_v2
    ADD CONSTRAINT audit_outbox_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: audit_outbox_v2_default audit_outbox_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_outbox_v2_default
    ADD CONSTRAINT audit_outbox_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: background_jobs background_jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.background_jobs
    ADD CONSTRAINT background_jobs_pkey PRIMARY KEY (id);

--
-- Name: background_jobs_v2 background_jobs_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.background_jobs_v2
    ADD CONSTRAINT background_jobs_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: background_jobs_v2_default background_jobs_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.background_jobs_v2_default
    ADD CONSTRAINT background_jobs_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: backup_catalog_runs backup_catalog_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.backup_catalog_runs
    ADD CONSTRAINT backup_catalog_runs_pkey PRIMARY KEY (id);

--
-- Name: backup_restore_drills backup_restore_drills_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.backup_restore_drills
    ADD CONSTRAINT backup_restore_drills_pkey PRIMARY KEY (id);

--
-- Name: beneficial_owners beneficial_owners_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.beneficial_owners
    ADD CONSTRAINT beneficial_owners_pkey PRIMARY KEY (id);

--
-- Name: business_calendar business_calendar_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.business_calendar
    ADD CONSTRAINT business_calendar_pkey PRIMARY KEY (jurisdiction, calendar_date);

--
-- Name: case_types case_types_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_types
    ADD CONSTRAINT case_types_pkey PRIMARY KEY (code);

--
-- Name: cashout_requests cashout_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cashout_requests
    ADD CONSTRAINT cashout_requests_pkey PRIMARY KEY (id);

--
-- Name: commission_profiles commission_profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.commission_profiles
    ADD CONSTRAINT commission_profiles_pkey PRIMARY KEY (id);

--
-- Name: communication_channel_status communication_channel_status_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.communication_channel_status
    ADD CONSTRAINT communication_channel_status_pkey PRIMARY KEY (channel);

--
-- Name: config_definitions config_definitions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.config_definitions
    ADD CONSTRAINT config_definitions_pkey PRIMARY KEY (key);

--
-- Name: confirmation_channels confirmation_channels_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.confirmation_channels
    ADD CONSTRAINT confirmation_channels_pkey PRIMARY KEY (id);

--
-- Name: credential_sets credential_sets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.credential_sets
    ADD CONSTRAINT credential_sets_pkey PRIMARY KEY (id);

--
-- Name: crypto_profiles crypto_profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.crypto_profiles
    ADD CONSTRAINT crypto_profiles_pkey PRIMARY KEY (id);

--
-- Name: currencies currencies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.currencies
    ADD CONSTRAINT currencies_pkey PRIMARY KEY (code);

--
-- Name: deadline_stages deadline_stages_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_stages
    ADD CONSTRAINT deadline_stages_pkey PRIMARY KEY (subject_type, subject_id, stage);

--
-- Name: detail_change_logs detail_change_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.detail_change_logs
    ADD CONSTRAINT detail_change_logs_pkey PRIMARY KEY (id);

--
-- Name: dispute_attachments dispute_attachments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.dispute_attachments
    ADD CONSTRAINT dispute_attachments_pkey PRIMARY KEY (id);

--
-- Name: disputes disputes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.disputes
    ADD CONSTRAINT disputes_pkey PRIMARY KEY (id);

--
-- Name: error_maps error_maps_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.error_maps
    ADD CONSTRAINT error_maps_pkey PRIMARY KEY (id);

--
-- Name: external_filing_adapters external_filing_adapters_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_filing_adapters
    ADD CONSTRAINT external_filing_adapters_pkey PRIMARY KEY (id);

--
-- Name: external_submissions external_submissions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_submissions
    ADD CONSTRAINT external_submissions_pkey PRIMARY KEY (id);

--
-- Name: feature_flags feature_flags_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.feature_flags
    ADD CONSTRAINT feature_flags_pkey PRIMARY KEY (key);

--
-- Name: financial_integrity_audit_runs financial_integrity_audit_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_audit_runs
    ADD CONSTRAINT financial_integrity_audit_runs_pkey PRIMARY KEY (id);

--
-- Name: financial_integrity_findings financial_integrity_findings_finding_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_finding_key_key UNIQUE (finding_key);

--
-- Name: financial_integrity_findings financial_integrity_findings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_pkey PRIMARY KEY (id);

--
-- Name: flow_steps flow_steps_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.flow_steps
    ADD CONSTRAINT flow_steps_pkey PRIMARY KEY (id);

--
-- Name: flows flows_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.flows
    ADD CONSTRAINT flows_pkey PRIMARY KEY (id);

--
-- Name: gateway_auth gateway_auth_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_auth
    ADD CONSTRAINT gateway_auth_pkey PRIMARY KEY (id);

--
-- Name: gateway_environments gateway_environments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_environments
    ADD CONSTRAINT gateway_environments_pkey PRIMARY KEY (id);

--
-- Name: gateway_health_events gateway_health_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_health_events
    ADD CONSTRAINT gateway_health_events_pkey PRIMARY KEY (id);

--
-- Name: gateway_health_samples gateway_health_samples_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_health_samples
    ADD CONSTRAINT gateway_health_samples_pkey PRIMARY KEY (id);

--
-- Name: gateway_inquiry_schedules gateway_inquiry_schedules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_inquiry_schedules
    ADD CONSTRAINT gateway_inquiry_schedules_pkey PRIMARY KEY (id);

--
-- Name: gateway_settings gateway_settings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_settings
    ADD CONSTRAINT gateway_settings_pkey PRIMARY KEY (id);

--
-- Name: gateway_status_events gateway_status_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_status_events
    ADD CONSTRAINT gateway_status_events_pkey PRIMARY KEY (id);

--
-- Name: gateway_version_evidence gateway_version_evidence_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_version_evidence
    ADD CONSTRAINT gateway_version_evidence_pkey PRIMARY KEY (id);

--
-- Name: gateway_versions gateway_versions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_versions
    ADD CONSTRAINT gateway_versions_pkey PRIMARY KEY (id);

--
-- Name: gateway_wire_logs gateway_wire_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_wire_logs
    ADD CONSTRAINT gateway_wire_logs_pkey PRIMARY KEY (id);

--
-- Name: gateways gateways_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateways
    ADD CONSTRAINT gateways_pkey PRIMARY KEY (id);

--
-- Name: gl_account_shards gl_account_shards_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_account_shards
    ADD CONSTRAINT gl_account_shards_pkey PRIMARY KEY (gl_account_id, shard_id);

--
-- Name: gl_accounts gl_accounts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_accounts
    ADD CONSTRAINT gl_accounts_pkey PRIMARY KEY (id);

--
-- Name: gl_shard_checkpoints gl_shard_checkpoints_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_shard_checkpoints
    ADD CONSTRAINT gl_shard_checkpoints_pkey PRIMARY KEY (gl_account_id, shard_id);

--
-- Name: gl_shard_repairs gl_shard_repairs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_shard_repairs
    ADD CONSTRAINT gl_shard_repairs_pkey PRIMARY KEY (id);

--
-- Name: idempotency_records idempotency_records_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.idempotency_records
    ADD CONSTRAINT idempotency_records_pkey PRIMARY KEY (scope_key, idempotency_key);

--
-- Name: inbound_event_dedupe inbound_event_dedupe_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_event_dedupe
    ADD CONSTRAINT inbound_event_dedupe_pkey PRIMARY KEY (gateway_code, dedupe_key);

--
-- Name: inbound_events inbound_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events
    ADD CONSTRAINT inbound_events_pkey PRIMARY KEY (id);

--
-- Name: inbound_events_v2 inbound_events_v2_dedupe_uidx; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events_v2
    ADD CONSTRAINT inbound_events_v2_dedupe_uidx UNIQUE (gateway_code, dedupe_key, created_at);

--
-- Name: inbound_events_v2_default inbound_events_v2_default_gateway_code_dedupe_key_created_a_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events_v2_default
    ADD CONSTRAINT inbound_events_v2_default_gateway_code_dedupe_key_created_a_key UNIQUE (gateway_code, dedupe_key, created_at);

--
-- Name: inbound_events_v2 inbound_events_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events_v2
    ADD CONSTRAINT inbound_events_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: inbound_events_v2_default inbound_events_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events_v2_default
    ADD CONSTRAINT inbound_events_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: incident_action_items incident_action_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_action_items
    ADD CONSTRAINT incident_action_items_pkey PRIMARY KEY (id);

--
-- Name: incident_communications incident_communications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_communications
    ADD CONSTRAINT incident_communications_pkey PRIMARY KEY (id);

--
-- Name: incident_links incident_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_links
    ADD CONSTRAINT incident_links_pkey PRIMARY KEY (id);

--
-- Name: incident_responders incident_responders_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_responders
    ADD CONSTRAINT incident_responders_pkey PRIMARY KEY (id);

--
-- Name: incident_timeline_entries incident_timeline_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_timeline_entries
    ADD CONSTRAINT incident_timeline_entries_pkey PRIMARY KEY (id);

--
-- Name: incidents incidents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_pkey PRIMARY KEY (id);

--
-- Name: join_requests join_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_pkey PRIMARY KEY (id);

--
-- Name: journal_entries journal_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_entries
    ADD CONSTRAINT journal_entries_pkey PRIMARY KEY (id);

--
-- Name: journal_lines journal_lines_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines
    ADD CONSTRAINT journal_lines_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_01 journal_lines_2023_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_01
    ADD CONSTRAINT journal_lines_2023_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_02 journal_lines_2023_02_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_02
    ADD CONSTRAINT journal_lines_2023_02_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_03 journal_lines_2023_03_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_03
    ADD CONSTRAINT journal_lines_2023_03_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_04 journal_lines_2023_04_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_04
    ADD CONSTRAINT journal_lines_2023_04_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_05 journal_lines_2023_05_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_05
    ADD CONSTRAINT journal_lines_2023_05_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_06 journal_lines_2023_06_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_06
    ADD CONSTRAINT journal_lines_2023_06_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_07 journal_lines_2023_07_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_07
    ADD CONSTRAINT journal_lines_2023_07_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_08 journal_lines_2023_08_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_08
    ADD CONSTRAINT journal_lines_2023_08_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_09 journal_lines_2023_09_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_09
    ADD CONSTRAINT journal_lines_2023_09_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_10 journal_lines_2023_10_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_10
    ADD CONSTRAINT journal_lines_2023_10_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_11 journal_lines_2023_11_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_11
    ADD CONSTRAINT journal_lines_2023_11_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2023_12 journal_lines_2023_12_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2023_12
    ADD CONSTRAINT journal_lines_2023_12_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_01 journal_lines_2024_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_01
    ADD CONSTRAINT journal_lines_2024_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_02 journal_lines_2024_02_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_02
    ADD CONSTRAINT journal_lines_2024_02_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_03 journal_lines_2024_03_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_03
    ADD CONSTRAINT journal_lines_2024_03_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_04 journal_lines_2024_04_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_04
    ADD CONSTRAINT journal_lines_2024_04_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_05 journal_lines_2024_05_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_05
    ADD CONSTRAINT journal_lines_2024_05_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_06 journal_lines_2024_06_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_06
    ADD CONSTRAINT journal_lines_2024_06_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_07 journal_lines_2024_07_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_07
    ADD CONSTRAINT journal_lines_2024_07_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_08 journal_lines_2024_08_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_08
    ADD CONSTRAINT journal_lines_2024_08_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_09 journal_lines_2024_09_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_09
    ADD CONSTRAINT journal_lines_2024_09_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_10 journal_lines_2024_10_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_10
    ADD CONSTRAINT journal_lines_2024_10_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_11 journal_lines_2024_11_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_11
    ADD CONSTRAINT journal_lines_2024_11_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2024_12 journal_lines_2024_12_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2024_12
    ADD CONSTRAINT journal_lines_2024_12_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_01 journal_lines_2025_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_01
    ADD CONSTRAINT journal_lines_2025_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_02 journal_lines_2025_02_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_02
    ADD CONSTRAINT journal_lines_2025_02_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_03 journal_lines_2025_03_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_03
    ADD CONSTRAINT journal_lines_2025_03_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_04 journal_lines_2025_04_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_04
    ADD CONSTRAINT journal_lines_2025_04_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_05 journal_lines_2025_05_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_05
    ADD CONSTRAINT journal_lines_2025_05_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_06 journal_lines_2025_06_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_06
    ADD CONSTRAINT journal_lines_2025_06_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_07 journal_lines_2025_07_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_07
    ADD CONSTRAINT journal_lines_2025_07_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_08 journal_lines_2025_08_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_08
    ADD CONSTRAINT journal_lines_2025_08_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_09 journal_lines_2025_09_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_09
    ADD CONSTRAINT journal_lines_2025_09_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_10 journal_lines_2025_10_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_10
    ADD CONSTRAINT journal_lines_2025_10_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_11 journal_lines_2025_11_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_11
    ADD CONSTRAINT journal_lines_2025_11_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2025_12 journal_lines_2025_12_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2025_12
    ADD CONSTRAINT journal_lines_2025_12_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_01 journal_lines_2026_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_01
    ADD CONSTRAINT journal_lines_2026_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_02 journal_lines_2026_02_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_02
    ADD CONSTRAINT journal_lines_2026_02_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_03 journal_lines_2026_03_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_03
    ADD CONSTRAINT journal_lines_2026_03_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_04 journal_lines_2026_04_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_04
    ADD CONSTRAINT journal_lines_2026_04_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_05 journal_lines_2026_05_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_05
    ADD CONSTRAINT journal_lines_2026_05_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_06 journal_lines_2026_06_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_06
    ADD CONSTRAINT journal_lines_2026_06_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_07 journal_lines_2026_07_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_07
    ADD CONSTRAINT journal_lines_2026_07_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_08 journal_lines_2026_08_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_08
    ADD CONSTRAINT journal_lines_2026_08_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_09 journal_lines_2026_09_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_09
    ADD CONSTRAINT journal_lines_2026_09_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_10 journal_lines_2026_10_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_10
    ADD CONSTRAINT journal_lines_2026_10_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_11 journal_lines_2026_11_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_11
    ADD CONSTRAINT journal_lines_2026_11_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2026_12 journal_lines_2026_12_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2026_12
    ADD CONSTRAINT journal_lines_2026_12_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_01 journal_lines_2027_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_01
    ADD CONSTRAINT journal_lines_2027_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_02 journal_lines_2027_02_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_02
    ADD CONSTRAINT journal_lines_2027_02_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_03 journal_lines_2027_03_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_03
    ADD CONSTRAINT journal_lines_2027_03_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_04 journal_lines_2027_04_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_04
    ADD CONSTRAINT journal_lines_2027_04_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_05 journal_lines_2027_05_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_05
    ADD CONSTRAINT journal_lines_2027_05_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_06 journal_lines_2027_06_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_06
    ADD CONSTRAINT journal_lines_2027_06_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_07 journal_lines_2027_07_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_07
    ADD CONSTRAINT journal_lines_2027_07_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_08 journal_lines_2027_08_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_08
    ADD CONSTRAINT journal_lines_2027_08_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_09 journal_lines_2027_09_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_09
    ADD CONSTRAINT journal_lines_2027_09_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_10 journal_lines_2027_10_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_10
    ADD CONSTRAINT journal_lines_2027_10_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_11 journal_lines_2027_11_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_11
    ADD CONSTRAINT journal_lines_2027_11_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2027_12 journal_lines_2027_12_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2027_12
    ADD CONSTRAINT journal_lines_2027_12_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_01 journal_lines_2028_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_01
    ADD CONSTRAINT journal_lines_2028_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_02 journal_lines_2028_02_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_02
    ADD CONSTRAINT journal_lines_2028_02_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_03 journal_lines_2028_03_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_03
    ADD CONSTRAINT journal_lines_2028_03_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_04 journal_lines_2028_04_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_04
    ADD CONSTRAINT journal_lines_2028_04_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_05 journal_lines_2028_05_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_05
    ADD CONSTRAINT journal_lines_2028_05_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_06 journal_lines_2028_06_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_06
    ADD CONSTRAINT journal_lines_2028_06_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_07 journal_lines_2028_07_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_07
    ADD CONSTRAINT journal_lines_2028_07_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_08 journal_lines_2028_08_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_08
    ADD CONSTRAINT journal_lines_2028_08_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_09 journal_lines_2028_09_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_09
    ADD CONSTRAINT journal_lines_2028_09_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_10 journal_lines_2028_10_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_10
    ADD CONSTRAINT journal_lines_2028_10_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_2028_11 journal_lines_2028_11_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_2028_11
    ADD CONSTRAINT journal_lines_2028_11_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_default journal_lines_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_default
    ADD CONSTRAINT journal_lines_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines journal_lines_shard_seq_positive; Type: CHECK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.journal_lines
    ADD CONSTRAINT journal_lines_shard_seq_positive CHECK ((shard_seq > 0)) NOT VALID;

--
-- Name: journal_lines_v2 journal_lines_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2
    ADD CONSTRAINT journal_lines_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_v2_2026_12 journal_lines_v2_2026_12_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2_2026_12
    ADD CONSTRAINT journal_lines_v2_2026_12_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_v2_2027_01 journal_lines_v2_2027_01_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2_2027_01
    ADD CONSTRAINT journal_lines_v2_2027_01_pkey PRIMARY KEY (id, created_at);

--
-- Name: journal_lines_v2_default journal_lines_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.journal_lines_v2_default
    ADD CONSTRAINT journal_lines_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: jurisdictions jurisdictions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jurisdictions
    ADD CONSTRAINT jurisdictions_pkey PRIMARY KEY (code);

--
-- Name: kyb_documents kyb_documents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_documents
    ADD CONSTRAINT kyb_documents_pkey PRIMARY KEY (id);

--
-- Name: kyb_revalidation_requests kyb_revalidation_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_revalidation_requests
    ADD CONSTRAINT kyb_revalidation_requests_pkey PRIMARY KEY (id);

--
-- Name: ledger_archive_manifests ledger_archive_manifests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ledger_archive_manifests
    ADD CONSTRAINT ledger_archive_manifests_pkey PRIMARY KEY (id);

--
-- Name: ledger_archive_manifests ledger_archive_manifests_uniq; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ledger_archive_manifests
    ADD CONSTRAINT ledger_archive_manifests_uniq UNIQUE (gl_account_id, shard_id, archived_through_seq);

--
-- Name: manual_instructions manual_instructions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.manual_instructions
    ADD CONSTRAINT manual_instructions_pkey PRIMARY KEY (id);

--
-- Name: merchant_events merchant_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_events
    ADD CONSTRAINT merchant_events_pkey PRIMARY KEY (id, created_at);

--
-- Name: merchant_events_default merchant_events_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_events_default
    ADD CONSTRAINT merchant_events_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: merchant_report_asset_bundles merchant_report_asset_bundles_id_merchant_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_asset_bundles
    ADD CONSTRAINT merchant_report_asset_bundles_id_merchant_key UNIQUE (id, merchant_id);

--
-- Name: merchant_report_asset_bundles merchant_report_asset_bundles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_asset_bundles
    ADD CONSTRAINT merchant_report_asset_bundles_pkey PRIMARY KEY (id);

--
-- Name: merchant_report_chrome_specs merchant_report_chrome_specs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_chrome_specs
    ADD CONSTRAINT merchant_report_chrome_specs_pkey PRIMARY KEY (id);

--
-- Name: merchant_report_execution_audit merchant_report_execution_audit_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_execution_audit
    ADD CONSTRAINT merchant_report_execution_audit_pkey PRIMARY KEY (id);

--
-- Name: merchant_report_rate_events merchant_report_rate_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_rate_events
    ADD CONSTRAINT merchant_report_rate_events_pkey PRIMARY KEY (id);

--
-- Name: merchant_report_specs merchant_report_specs_id_merchant_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_specs
    ADD CONSTRAINT merchant_report_specs_id_merchant_key UNIQUE (id, merchant_id);

--
-- Name: merchant_report_specs merchant_report_specs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_specs
    ADD CONSTRAINT merchant_report_specs_pkey PRIMARY KEY (id);

--
-- Name: merchant_report_studio_status merchant_report_studio_status_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_studio_status
    ADD CONSTRAINT merchant_report_studio_status_pkey PRIMARY KEY (merchant_id);

--
-- Name: merchant_webhook_deliveries merchant_webhook_deliveries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_deliveries
    ADD CONSTRAINT merchant_webhook_deliveries_pkey PRIMARY KEY (id);

--
-- Name: merchant_webhook_deliveries_v2 merchant_webhook_deliveries_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_deliveries_v2
    ADD CONSTRAINT merchant_webhook_deliveries_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: merchant_webhook_deliveries_v2_default merchant_webhook_deliveries_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_deliveries_v2_default
    ADD CONSTRAINT merchant_webhook_deliveries_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: merchant_webhook_endpoints merchant_webhook_endpoints_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_endpoints
    ADD CONSTRAINT merchant_webhook_endpoints_pkey PRIMARY KEY (id);

--
-- Name: merchants merchants_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchants
    ADD CONSTRAINT merchants_pkey PRIMARY KEY (id);

--
-- Name: mfa_challenges mfa_challenges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.mfa_challenges
    ADD CONSTRAINT mfa_challenges_pkey PRIMARY KEY (id);

--
-- Name: notification_templates notification_templates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_templates
    ADD CONSTRAINT notification_templates_pkey PRIMARY KEY (id);

--
-- Name: notifications notifications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notifications
    ADD CONSTRAINT notifications_pkey PRIMARY KEY (id);

--
-- Name: notifications_v2 notifications_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notifications_v2
    ADD CONSTRAINT notifications_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: notifications_v2_default notifications_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notifications_v2_default
    ADD CONSTRAINT notifications_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: oauth_login_tickets oauth_login_tickets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oauth_login_tickets
    ADD CONSTRAINT oauth_login_tickets_pkey PRIMARY KEY (id);

--
-- Name: oauth_states oauth_states_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oauth_states
    ADD CONSTRAINT oauth_states_pkey PRIMARY KEY (id);

--
-- Name: operator_case_events operator_case_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_case_events
    ADD CONSTRAINT operator_case_events_pkey PRIMARY KEY (id);

--
-- Name: operator_case_links operator_case_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_case_links
    ADD CONSTRAINT operator_case_links_pkey PRIMARY KEY (id);

--
-- Name: operator_cases operator_cases_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases
    ADD CONSTRAINT operator_cases_pkey PRIMARY KEY (id);

--
-- Name: outbox_events outbox_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.outbox_events
    ADD CONSTRAINT outbox_events_pkey PRIMARY KEY (id);

--
-- Name: outbox_events_v2 outbox_events_v2_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.outbox_events_v2
    ADD CONSTRAINT outbox_events_v2_pkey PRIMARY KEY (id, created_at);

--
-- Name: outbox_events_v2_default outbox_events_v2_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.outbox_events_v2_default
    ADD CONSTRAINT outbox_events_v2_default_pkey PRIMARY KEY (id, created_at);

--
-- Name: payment_attempt_details payment_attempt_details_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempt_details
    ADD CONSTRAINT payment_attempt_details_pkey PRIMARY KEY (attempt_id);

--
-- Name: payment_attempts_archive payment_attempts_archive_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts_archive
    ADD CONSTRAINT payment_attempts_archive_pkey PRIMARY KEY (id, terminal_at);

--
-- Name: payment_attempts_archive_default payment_attempts_archive_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts_archive_default
    ADD CONSTRAINT payment_attempts_archive_default_pkey PRIMARY KEY (id, terminal_at);

--
-- Name: payment_attempts payment_attempts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_pkey PRIMARY KEY (id);

--
-- Name: payment_attempts payment_attempts_wallet_pair_check; Type: CHECK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.payment_attempts
    ADD CONSTRAINT payment_attempts_wallet_pair_check CHECK (((wallet_id IS NULL) = (wallet_gl_account_id IS NULL))) NOT VALID;

--
-- Name: payment_links payment_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_links
    ADD CONSTRAINT payment_links_pkey PRIMARY KEY (id);

--
-- Name: platform_setting_secrets platform_setting_secrets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.platform_setting_secrets
    ADD CONSTRAINT platform_setting_secrets_pkey PRIMARY KEY (id);

--
-- Name: platform_settings platform_settings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.platform_settings
    ADD CONSTRAINT platform_settings_pkey PRIMARY KEY (id);

--
-- Name: poll_policies poll_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.poll_policies
    ADD CONSTRAINT poll_policies_pkey PRIMARY KEY (id);

--
-- Name: pos_screens pos_screens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pos_screens
    ADD CONSTRAINT pos_screens_pkey PRIMARY KEY (id);

--
-- Name: pos_terminals pos_terminals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pos_terminals
    ADD CONSTRAINT pos_terminals_pkey PRIMARY KEY (id);

--
-- Name: rail_fields rail_fields_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rail_fields
    ADD CONSTRAINT rail_fields_pkey PRIMARY KEY (id);

--
-- Name: rail_routes rail_routes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rail_routes
    ADD CONSTRAINT rail_routes_pkey PRIMARY KEY (id);

--
-- Name: rails rails_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rails
    ADD CONSTRAINT rails_pkey PRIMARY KEY (id);

--
-- Name: reconciliation_items reconciliation_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reconciliation_items
    ADD CONSTRAINT reconciliation_items_pkey PRIMARY KEY (id);

--
-- Name: reconciliation_runs reconciliation_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reconciliation_runs
    ADD CONSTRAINT reconciliation_runs_pkey PRIMARY KEY (id);

--
-- Name: redirect_definitions redirect_definitions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.redirect_definitions
    ADD CONSTRAINT redirect_definitions_pkey PRIMARY KEY (id);

--
-- Name: refresh_token_families refresh_token_families_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_token_families
    ADD CONSTRAINT refresh_token_families_pkey PRIMARY KEY (id);

--
-- Name: regulator_profiles regulator_profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulator_profiles
    ADD CONSTRAINT regulator_profiles_pkey PRIMARY KEY (code);

--
-- Name: regulatory_report_outputs regulatory_report_outputs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_outputs
    ADD CONSTRAINT regulatory_report_outputs_pkey PRIMARY KEY (id);

--
-- Name: regulatory_report_schemas regulatory_report_schemas_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_schemas
    ADD CONSTRAINT regulatory_report_schemas_pkey PRIMARY KEY (id);

--
-- Name: regulatory_reports regulatory_reports_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_reports
    ADD CONSTRAINT regulatory_reports_pkey PRIMARY KEY (id);

--
-- Name: regulatory_rule_schema_bindings regulatory_rule_schema_bindings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_rule_schema_bindings
    ADD CONSTRAINT regulatory_rule_schema_bindings_pkey PRIMARY KEY (id);

--
-- Name: regulatory_schema_default_bindings regulatory_schema_default_bindings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_schema_default_bindings
    ADD CONSTRAINT regulatory_schema_default_bindings_pkey PRIMARY KEY (id);

--
-- Name: report_asset_bundle_entries report_asset_bundle_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_asset_bundle_entries
    ADD CONSTRAINT report_asset_bundle_entries_pkey PRIMARY KEY (id);

--
-- Name: report_asset_bundles report_asset_bundles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_asset_bundles
    ADD CONSTRAINT report_asset_bundles_pkey PRIMARY KEY (id);

--
-- Name: report_chrome_specs report_chrome_specs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_chrome_specs
    ADD CONSTRAINT report_chrome_specs_pkey PRIMARY KEY (id);

--
-- Name: report_definition_specs report_definition_specs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_definition_specs
    ADD CONSTRAINT report_definition_specs_pkey PRIMARY KEY (id);

--
-- Name: report_execution_audit report_execution_audit_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_execution_audit
    ADD CONSTRAINT report_execution_audit_pkey PRIMARY KEY (id);

--
-- Name: reporting_rules reporting_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reporting_rules
    ADD CONSTRAINT reporting_rules_pkey PRIMARY KEY (id);

--
-- Name: retention_allowlist retention_allowlist_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.retention_allowlist
    ADD CONSTRAINT retention_allowlist_pkey PRIMARY KEY (table_name);

--
-- Name: retention_runs retention_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.retention_runs
    ADD CONSTRAINT retention_runs_pkey PRIMARY KEY (id);

--
-- Name: retry_policies retry_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.retry_policies
    ADD CONSTRAINT retry_policies_pkey PRIMARY KEY (name);

--
-- Name: rm_ledger_daily_balances rm_ledger_daily_balances_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rm_ledger_daily_balances
    ADD CONSTRAINT rm_ledger_daily_balances_pkey PRIMARY KEY (balance_date, gl_account_id, currency, shard_id);

--
-- Name: rm_merchant_daily_stats rm_merchant_daily_stats_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rm_merchant_daily_stats
    ADD CONSTRAINT rm_merchant_daily_stats_pkey PRIMARY KEY (merchant_id, day, currency);

--
-- Name: rm_route_daily_volumes rm_route_daily_volumes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rm_route_daily_volumes
    ADD CONSTRAINT rm_route_daily_volumes_pkey PRIMARY KEY (route_id, day, currency);

--
-- Name: route_health_events route_health_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.route_health_events
    ADD CONSTRAINT route_health_events_pkey PRIMARY KEY (id);

--
-- Name: route_health_probes route_health_probes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.route_health_probes
    ADD CONSTRAINT route_health_probes_pkey PRIMARY KEY (id);

--
-- Name: sandbox_sync_audits sandbox_sync_audits_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sandbox_sync_audits
    ADD CONSTRAINT sandbox_sync_audits_pkey PRIMARY KEY (id);

--
-- Name: schema_versions schema_versions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.schema_versions
    ADD CONSTRAINT schema_versions_pkey PRIMARY KEY (id);

--
-- Name: session_revocations session_revocations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.session_revocations
    ADD CONSTRAINT session_revocations_pkey PRIMARY KEY (jti);

--
-- Name: session_signing_keys session_signing_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.session_signing_keys
    ADD CONSTRAINT session_signing_keys_pkey PRIMARY KEY (kid);

--
-- Name: sla_policies sla_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sla_policies
    ADD CONSTRAINT sla_policies_pkey PRIMARY KEY (domain, severity_or_priority);

--
-- Name: statement_sources statement_sources_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.statement_sources
    ADD CONSTRAINT statement_sources_pkey PRIMARY KEY (id);

--
-- Name: status_rules status_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.status_rules
    ADD CONSTRAINT status_rules_pkey PRIMARY KEY (id);

--
-- Name: step_outputs step_outputs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.step_outputs
    ADD CONSTRAINT step_outputs_pkey PRIMARY KEY (id);

--
-- Name: step_parameters step_parameters_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.step_parameters
    ADD CONSTRAINT step_parameters_pkey PRIMARY KEY (id);

--
-- Name: storage_object_access_logs storage_object_access_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_object_access_logs
    ADD CONSTRAINT storage_object_access_logs_pkey PRIMARY KEY (id);

--
-- Name: storage_object_locks storage_object_locks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_object_locks
    ADD CONSTRAINT storage_object_locks_pkey PRIMARY KEY (id);

--
-- Name: storage_objects storage_objects_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_objects
    ADD CONSTRAINT storage_objects_pkey PRIMARY KEY (id);

--
-- Name: system_execution_plane system_execution_plane_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.system_execution_plane
    ADD CONSTRAINT system_execution_plane_pkey PRIMARY KEY (id);

--
-- Name: report_asset_bundle_entries uq_report_asset_entries_bundle_path; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_asset_bundle_entries
    ADD CONSTRAINT uq_report_asset_entries_bundle_path UNIQUE (bundle_id, relative_path);

--
-- Name: storage_object_locks uq_storage_object_locks_holder; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_object_locks
    ADD CONSTRAINT uq_storage_object_locks_holder UNIQUE (object_id, holder_type, holder_id);

--
-- Name: storage_objects uq_storage_objects_bucket_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_objects
    ADD CONSTRAINT uq_storage_objects_bucket_key UNIQUE (bucket, storage_key);

--
-- Name: user_access_roles user_access_roles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_access_roles
    ADD CONSTRAINT user_access_roles_pkey PRIMARY KEY (user_id, role_id);

--
-- Name: user_identities user_identities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT user_identities_pkey PRIMARY KEY (id);

--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);

--
-- Name: velocity_rules velocity_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.velocity_rules
    ADD CONSTRAINT velocity_rules_pkey PRIMARY KEY (id);

--
-- Name: wallets wallets_id_gl_account_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wallets
    ADD CONSTRAINT wallets_id_gl_account_id_key UNIQUE (id, gl_account_id);

--
-- Name: wallets wallets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wallets
    ADD CONSTRAINT wallets_pkey PRIMARY KEY (id);

--
-- Name: webhook_delivery_attempts webhook_delivery_attempts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.webhook_delivery_attempts
    ADD CONSTRAINT webhook_delivery_attempts_pkey PRIMARY KEY (id);

--
-- Name: widget_definitions widget_definitions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.widget_definitions
    ADD CONSTRAINT widget_definitions_pkey PRIMARY KEY (id);

--
-- Name: worker_controls worker_controls_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.worker_controls
    ADD CONSTRAINT worker_controls_pkey PRIMARY KEY (name);

--
-- Name: worker_cursors worker_cursors_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.worker_cursors
    ADD CONSTRAINT worker_cursors_pkey PRIMARY KEY (name);

--
-- Name: academy_certificates_issuance_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX academy_certificates_issuance_key ON public.academy_certificates USING btree (user_id, track_id, earned_at);

--
-- Name: academy_certificates_one_active_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX academy_certificates_one_active_key ON public.academy_certificates USING btree (user_id, track_id) WHERE (status = 'ACTIVE'::public."AcademyCertificateStatus");

--
-- Name: access_role_authorities_authority_key_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX access_role_authorities_authority_key_idx ON public.access_role_authorities USING btree (authority_key, role_id);

--
-- Name: access_roles_name_lower_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX access_roles_name_lower_key ON public.access_roles USING btree (lower(name));

--
-- Name: access_roles_slug_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX access_roles_slug_key ON public.access_roles USING btree (slug);

--
-- Name: access_roles_status_system_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX access_roles_status_system_idx ON public.access_roles USING btree (status, is_system);

--
-- Name: access_token_ips_token_id_cidr_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX access_token_ips_token_id_cidr_key ON public.access_token_ips USING btree (token_id, cidr);

--
-- Name: access_tokens_application_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX access_tokens_application_id_idx ON public.access_tokens USING btree (application_id);

--
-- Name: access_tokens_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX access_tokens_merchant_id_idx ON public.access_tokens USING btree (merchant_id);

--
-- Name: access_tokens_merchant_id_revoked_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX access_tokens_merchant_id_revoked_at_idx ON public.access_tokens USING btree (merchant_id, revoked_at);

--
-- Name: access_tokens_public_id_uidx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX access_tokens_public_id_uidx ON public.access_tokens USING btree (public_id) WHERE (public_id IS NOT NULL);

--
-- Name: access_tokens_token_hash_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX access_tokens_token_hash_key ON public.access_tokens USING btree (token_hash);

--
-- Name: adjustments_created_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_created_id_idx ON public.adjustments USING btree (created_at DESC, id DESC);

--
-- Name: adjustments_dispute_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX adjustments_dispute_id_key ON public.adjustments USING btree (dispute_id);

--
-- Name: adjustments_finding_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_finding_id_idx ON public.adjustments USING btree (finding_id) WHERE (finding_id IS NOT NULL);

--
-- Name: adjustments_journal_entry_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX adjustments_journal_entry_id_key ON public.adjustments USING btree (journal_entry_id);

--
-- Name: adjustments_original_journal_entry_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_original_journal_entry_id_idx ON public.adjustments USING btree (original_journal_entry_id) WHERE (original_journal_entry_id IS NOT NULL);

--
-- Name: adjustments_provider_idempotency_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX adjustments_provider_idempotency_key ON public.adjustments USING btree (provider_idempotency_key) WHERE (provider_idempotency_key IS NOT NULL);

--
-- Name: adjustments_reclass_unique_open_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX adjustments_reclass_unique_open_idx ON public.adjustments USING btree (original_journal_entry_id, source_gl_account_id, target_gl_account_id) WHERE ((type = 'WALLET_RECLASSIFICATION'::public."AdjustmentType") AND (state = ANY (ARRAY['PENDING_REVIEW'::public."AdjustmentState", 'APPROVED'::public."AdjustmentState", 'EXECUTING'::public."AdjustmentState", 'EXECUTED'::public."AdjustmentState"])));

--
-- Name: adjustments_reverses_adjustment_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX adjustments_reverses_adjustment_id_key ON public.adjustments USING btree (reverses_adjustment_id) WHERE (reverses_adjustment_id IS NOT NULL);

--
-- Name: adjustments_sandbox_client_idempotency_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX adjustments_sandbox_client_idempotency_key ON public.adjustments USING btree (source_attempt_id, client_idempotency_key) WHERE ((client_idempotency_key IS NOT NULL) AND (type = 'REFUND'::public."AdjustmentType"));

--
-- Name: adjustments_sandbox_operation_recovery; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_sandbox_operation_recovery ON public.adjustments USING btree (next_reconcile_at, updated_at) WHERE (provider_operation_state = ANY (ARRAY['RESERVED'::text, 'DISPATCHING'::text, 'PROVIDER_CONFIRMED'::text, 'AMBIGUOUS'::text, 'RECONCILIATION_REQUIRED'::text]));

--
-- Name: adjustments_source_attempt_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_source_attempt_id_idx ON public.adjustments USING btree (source_attempt_id);

--
-- Name: adjustments_state_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_state_created_at_idx ON public.adjustments USING btree (state, created_at);

--
-- Name: adjustments_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_state_idx ON public.adjustments USING btree (state);

--
-- Name: adjustments_target_gl_account_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_target_gl_account_id_idx ON public.adjustments USING btree (target_gl_account_id);

--
-- Name: adjustments_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_trgm_search_idx ON public.adjustments USING gin (reason public.gin_trgm_ops, external_dispute_ref public.gin_trgm_ops, provider_refund_ref public.gin_trgm_ops);

--
-- Name: adjustments_type_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX adjustments_type_created_at_idx ON public.adjustments USING btree (type, created_at);

--
-- Name: aml_cases_created_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_created_id_idx ON public.aml_cases USING btree (created_at DESC, id DESC);

--
-- Name: aml_cases_severity_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_severity_status_idx ON public.aml_cases USING btree (severity, status);

--
-- Name: aml_cases_sla_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_sla_due_at_idx ON public.aml_cases USING btree (sla_due_at);

--
-- Name: aml_cases_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_status_created_at_idx ON public.aml_cases USING btree (status, created_at);

--
-- Name: aml_cases_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_status_idx ON public.aml_cases USING btree (status);

--
-- Name: aml_cases_subject_type_subject_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_subject_type_subject_id_idx ON public.aml_cases USING btree (subject_type, subject_id);

--
-- Name: aml_cases_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_cases_trgm_search_idx ON public.aml_cases USING gin (subject_id public.gin_trgm_ops, trigger_reason public.gin_trgm_ops);

--
-- Name: aml_rules_active_code_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_rules_active_code_idx ON public.aml_rules USING btree (active, code);

--
-- Name: aml_rules_active_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_rules_active_idx ON public.aml_rules USING btree (active);

--
-- Name: aml_rules_code_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX aml_rules_code_key ON public.aml_rules USING btree (code);

--
-- Name: aml_rules_rule_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_rules_rule_type_idx ON public.aml_rules USING btree (rule_type);

--
-- Name: aml_rules_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_rules_trgm_search_idx ON public.aml_rules USING gin (code public.gin_trgm_ops, name public.gin_trgm_ops);

--
-- Name: aml_screening_matches_screening_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_screening_matches_screening_id_idx ON public.aml_screening_matches USING btree (screening_id);

--
-- Name: aml_screenings_provider_code_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_screenings_provider_code_idx ON public.aml_screenings USING btree (provider_code);

--
-- Name: aml_screenings_result_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_screenings_result_idx ON public.aml_screenings USING btree (result);

--
-- Name: aml_screenings_result_requested_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_screenings_result_requested_at_idx ON public.aml_screenings USING btree (result, requested_at);

--
-- Name: aml_screenings_subject_type_subject_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_screenings_subject_type_subject_id_idx ON public.aml_screenings USING btree (subject_type, subject_id);

--
-- Name: aml_screenings_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX aml_screenings_trgm_search_idx ON public.aml_screenings USING gin (subject_id public.gin_trgm_ops, provider_code public.gin_trgm_ops, provider_request_ref public.gin_trgm_ops);

--
-- Name: applications_assigned_wallet_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX applications_assigned_wallet_id_idx ON public.applications USING btree (assigned_wallet_id);

--
-- Name: applications_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX applications_merchant_id_idx ON public.applications USING btree (merchant_id);

--
-- Name: applications_merchant_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX applications_merchant_id_status_idx ON public.applications USING btree (merchant_id, status);

--
-- Name: approval_requests_checker_user_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_checker_user_id_idx ON public.approval_requests USING btree (checker_user_id);

--
-- Name: approval_requests_created_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_created_id_idx ON public.approval_requests USING btree (created_at DESC, id DESC);

--
-- Name: approval_requests_maker_user_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_maker_user_id_idx ON public.approval_requests USING btree (maker_user_id);

--
-- Name: approval_requests_one_open_subject_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX approval_requests_one_open_subject_idx ON public.approval_requests USING btree (upper(subject_type), subject_id) WHERE (state = ANY (ARRAY['PENDING_REVIEW'::public."ApprovalState", 'DRAFT'::public."ApprovalState", 'APPROVED'::public."ApprovalState"]));

--
-- Name: approval_requests_single_open_access_role_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX approval_requests_single_open_access_role_idx ON public.approval_requests USING btree (subject_type, subject_id) WHERE ((subject_type = 'ACCESS_ROLE'::text) AND (state = ANY (ARRAY['PENDING_REVIEW'::public."ApprovalState", 'DRAFT'::public."ApprovalState", 'APPROVED'::public."ApprovalState"])));

--
-- Name: approval_requests_state_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_state_created_at_idx ON public.approval_requests USING btree (state, created_at);

--
-- Name: approval_requests_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_state_idx ON public.approval_requests USING btree (state);

--
-- Name: approval_requests_subject_type_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_subject_type_state_idx ON public.approval_requests USING btree (subject_type, state);

--
-- Name: approval_requests_subject_type_subject_id_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_subject_type_subject_id_state_idx ON public.approval_requests USING btree (subject_type, subject_id, state);

--
-- Name: approval_requests_trgm_subject_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX approval_requests_trgm_subject_idx ON public.approval_requests USING gin (subject_id public.gin_trgm_ops, subject_type public.gin_trgm_ops);

--
-- Name: assets_name_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX assets_name_key ON public.assets USING btree (name);

--
-- Name: assets_sha256_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX assets_sha256_key ON public.assets USING btree (sha256);

--
-- Name: attempt_groups_link_id_customer_fingerprint_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX attempt_groups_link_id_customer_fingerprint_key ON public.attempt_groups USING btree (link_id, customer_fingerprint);

--
-- Name: attempt_step_logs_attempt_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX attempt_step_logs_attempt_id_created_at_idx ON public.attempt_step_logs USING btree (attempt_id, created_at);

--
-- Name: audit_chain_anchors_last_seq_no_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX audit_chain_anchors_last_seq_no_key ON public.audit_chain_anchors USING btree (last_seq_no);

--
-- Name: audit_log_actor_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_log_actor_id_created_at_idx ON public.audit_log USING btree (actor_id, created_at);

--
-- Name: audit_log_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_log_created_at_idx ON public.audit_log USING btree (created_at);

--
-- Name: audit_log_entity_type_entity_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_log_entity_type_entity_id_created_at_idx ON public.audit_log USING btree (entity_type, entity_id, created_at);

--
-- Name: audit_log_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_log_trgm_search_idx ON public.audit_log USING gin (action public.gin_trgm_ops, entity_type public.gin_trgm_ops, entity_id public.gin_trgm_ops, role public.gin_trgm_ops);

--
-- Name: audit_outbox_shipped_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_outbox_shipped_idx ON public.audit_outbox USING btree (shipped_at) WHERE (shipped_at IS NOT NULL);

--
-- Name: audit_outbox_unshipped_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_outbox_unshipped_idx ON public.audit_outbox USING btree (created_at, id) INCLUDE (lease_until) WHERE (shipped_at IS NULL);

--
-- Name: background_jobs_queued_partial_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX background_jobs_queued_partial_idx ON public.background_jobs USING btree (available_at) INCLUDE (id, job_type, reference_type, reference_id) WHERE (state = 'QUEUED'::public."BackgroundJobState");

--
-- Name: background_jobs_reference_type_reference_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX background_jobs_reference_type_reference_id_idx ON public.background_jobs USING btree (reference_type, reference_id);

--
-- Name: background_jobs_state_available_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX background_jobs_state_available_at_idx ON public.background_jobs USING btree (state, available_at);

--
-- Name: background_jobs_state_locked_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX background_jobs_state_locked_at_idx ON public.background_jobs USING btree (state, locked_at);

--
-- Name: backup_catalog_runs_started_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX backup_catalog_runs_started_at_idx ON public.backup_catalog_runs USING btree (started_at);

--
-- Name: backup_catalog_runs_target_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX backup_catalog_runs_target_status_idx ON public.backup_catalog_runs USING btree (target, status);

--
-- Name: backup_restore_drills_started_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX backup_restore_drills_started_at_idx ON public.backup_restore_drills USING btree (started_at);

--
-- Name: backup_restore_drills_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX backup_restore_drills_status_idx ON public.backup_restore_drills USING btree (status);

--
-- Name: beneficial_owners_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX beneficial_owners_merchant_id_idx ON public.beneficial_owners USING btree (merchant_id);

--
-- Name: beneficial_owners_national_id_hash_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX beneficial_owners_national_id_hash_idx ON public.beneficial_owners USING btree (national_id_hash);

--
-- Name: beneficial_owners_screening_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX beneficial_owners_screening_status_idx ON public.beneficial_owners USING btree (screening_status);

--
-- Name: cashout_requests_merchant_id_idempotency_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX cashout_requests_merchant_id_idempotency_key_key ON public.cashout_requests USING btree (merchant_id, idempotency_key);

--
-- Name: cashout_requests_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cashout_requests_merchant_id_idx ON public.cashout_requests USING btree (merchant_id);

--
-- Name: cashout_requests_merchant_id_state_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cashout_requests_merchant_id_state_created_at_idx ON public.cashout_requests USING btree (merchant_id, state, created_at);

--
-- Name: cashout_requests_wallet_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cashout_requests_wallet_id_created_at_idx ON public.cashout_requests USING btree (wallet_id, created_at);

--
-- Name: cashout_requests_wallet_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cashout_requests_wallet_id_idx ON public.cashout_requests USING btree (wallet_id);

--
-- Name: commission_profiles_application_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX commission_profiles_application_id_idx ON public.commission_profiles USING btree (application_id);

--
-- Name: commission_profiles_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX commission_profiles_merchant_id_idx ON public.commission_profiles USING btree (merchant_id);

--
-- Name: commission_profiles_seed_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX commission_profiles_seed_key_key ON public.commission_profiles USING btree (seed_key);

--
-- Name: confirmation_channels_gateway_version_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX confirmation_channels_gateway_version_id_idx ON public.confirmation_channels USING btree (gateway_version_id);

--
-- Name: confirmation_channels_path_token_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX confirmation_channels_path_token_key ON public.confirmation_channels USING btree (path_token);

--
-- Name: confirmation_channels_route_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX confirmation_channels_route_id_idx ON public.confirmation_channels USING btree (route_id);

--
-- Name: credential_sets_env_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX credential_sets_env_idx ON public.credential_sets USING btree (env);

--
-- Name: credential_sets_gateway_id_env_external_merchant_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX credential_sets_gateway_id_env_external_merchant_id_key ON public.credential_sets USING btree (gateway_id, env, external_merchant_id);

--
-- Name: credential_sets_owner_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX credential_sets_owner_merchant_id_idx ON public.credential_sets USING btree (owner_merchant_id);

--
-- Name: credential_sets_owner_merchant_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX credential_sets_owner_merchant_id_status_idx ON public.credential_sets USING btree (owner_merchant_id, status);

--
-- Name: crypto_profiles_gateway_version_id_name_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX crypto_profiles_gateway_version_id_name_key ON public.crypto_profiles USING btree (gateway_version_id, name);

--
-- Name: deadline_stages_fired_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX deadline_stages_fired_idx ON public.deadline_stages USING btree (fired_at);

--
-- Name: detail_change_logs_entity_type_entity_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX detail_change_logs_entity_type_entity_id_idx ON public.detail_change_logs USING btree (entity_type, entity_id);

--
-- Name: detail_change_logs_merchant_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX detail_change_logs_merchant_id_created_at_idx ON public.detail_change_logs USING btree (merchant_id, created_at);

--
-- Name: disputes_attempt_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX disputes_attempt_id_idx ON public.disputes USING btree (attempt_id);

--
-- Name: disputes_gateway_id_external_dispute_ref_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX disputes_gateway_id_external_dispute_ref_key ON public.disputes USING btree (gateway_id, external_dispute_ref);

--
-- Name: disputes_status_evidence_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX disputes_status_evidence_due_at_idx ON public.disputes USING btree (status, evidence_due_at);

--
-- Name: disputes_status_opened_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX disputes_status_opened_at_idx ON public.disputes USING btree (status, opened_at);

--
-- Name: disputes_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX disputes_trgm_search_idx ON public.disputes USING gin (external_dispute_ref public.gin_trgm_ops, reason_code public.gin_trgm_ops);

--
-- Name: error_maps_gateway_version_id_gateway_code_canonical_error_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX error_maps_gateway_version_id_gateway_code_canonical_error_key ON public.error_maps USING btree (gateway_version_id, gateway_code, canonical_error);

--
-- Name: external_filing_adapters_authority_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX external_filing_adapters_authority_status_idx ON public.external_filing_adapters USING btree (authority, status);

--
-- Name: external_filing_adapters_name_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX external_filing_adapters_name_key ON public.external_filing_adapters USING btree (name);

--
-- Name: external_submissions_adapter_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX external_submissions_adapter_id_status_idx ON public.external_submissions USING btree (adapter_id, status);

--
-- Name: external_submissions_open_report_adapter_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX external_submissions_open_report_adapter_key ON public.external_submissions USING btree (report_id, adapter_id) WHERE (status = ANY (ARRAY['PENDING'::public."ExternalSubmissionStatus", 'SUBMITTED'::public."ExternalSubmissionStatus", 'ACKNOWLEDGED'::public."ExternalSubmissionStatus"]));

--
-- Name: external_submissions_report_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX external_submissions_report_id_created_at_idx ON public.external_submissions USING btree (report_id, created_at);

--
-- Name: financial_integrity_audit_runs_plane_completed_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_audit_runs_plane_completed_idx ON public.financial_integrity_audit_runs USING btree (execution_plane, completed_at DESC NULLS LAST, id DESC);

--
-- Name: financial_integrity_findings_code_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_findings_code_idx ON public.financial_integrity_findings USING btree (execution_plane, code, status);

--
-- Name: financial_integrity_findings_journal_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_findings_journal_idx ON public.financial_integrity_findings USING btree (journal_entry_id) WHERE (journal_entry_id IS NOT NULL);

--
-- Name: financial_integrity_findings_merchant_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_findings_merchant_idx ON public.financial_integrity_findings USING btree (merchant_id, status) WHERE (merchant_id IS NOT NULL);

--
-- Name: financial_integrity_findings_source_ref_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_findings_source_ref_idx ON public.financial_integrity_findings USING btree (source_entity_type, source_reference) WHERE (source_reference IS NOT NULL);

--
-- Name: financial_integrity_findings_status_sev_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_findings_status_sev_idx ON public.financial_integrity_findings USING btree (execution_plane, status, severity, last_detected_at DESC, id DESC);

--
-- Name: financial_integrity_findings_wallet_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX financial_integrity_findings_wallet_idx ON public.financial_integrity_findings USING btree (wallet_id, status) WHERE (wallet_id IS NOT NULL);

--
-- Name: flow_steps_flow_id_order_index_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX flow_steps_flow_id_order_index_key ON public.flow_steps USING btree (flow_id, order_index);

--
-- Name: flows_gateway_version_id_phase_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX flows_gateway_version_id_phase_idx ON public.flows USING btree (gateway_version_id, phase);

--
-- Name: gateway_auth_gateway_version_id_env_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_auth_gateway_version_id_env_key ON public.gateway_auth USING btree (gateway_version_id, env);

--
-- Name: gateway_environments_gateway_version_id_env_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_environments_gateway_version_id_env_key ON public.gateway_environments USING btree (gateway_version_id, env);

--
-- Name: gateway_health_events_gateway_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_health_events_gateway_id_created_at_idx ON public.gateway_health_events USING btree (gateway_id, created_at);

--
-- Name: gateway_health_samples_route_id_window_start_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_health_samples_route_id_window_start_key ON public.gateway_health_samples USING btree (route_id, window_start);

--
-- Name: gateway_inquiry_schedules_attempt_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_inquiry_schedules_attempt_id_status_idx ON public.gateway_inquiry_schedules USING btree (attempt_id, status);

--
-- Name: gateway_inquiry_schedules_operator_case_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_inquiry_schedules_operator_case_id_idx ON public.gateway_inquiry_schedules USING btree (operator_case_id);

--
-- Name: gateway_inquiry_schedules_source_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_inquiry_schedules_source_status_idx ON public.gateway_inquiry_schedules USING btree (source, status);

--
-- Name: gateway_inquiry_schedules_status_next_run_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_inquiry_schedules_status_next_run_at_idx ON public.gateway_inquiry_schedules USING btree (status, next_run_at);

--
-- Name: gateway_inquiry_schedules_trgm_reason_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_inquiry_schedules_trgm_reason_idx ON public.gateway_inquiry_schedules USING gin (reason public.gin_trgm_ops);

--
-- Name: gateway_settings_gateway_version_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_settings_gateway_version_id_key ON public.gateway_settings USING btree (gateway_version_id);

--
-- Name: gateway_status_events_gateway_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_status_events_gateway_id_created_at_idx ON public.gateway_status_events USING btree (gateway_id, created_at);

--
-- Name: gateway_version_evidence_gateway_version_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_version_evidence_gateway_version_id_key ON public.gateway_version_evidence USING btree (gateway_version_id);

--
-- Name: gateway_versions_content_hash_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_versions_content_hash_key ON public.gateway_versions USING btree (content_hash);

--
-- Name: gateway_versions_gateway_id_version_number_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateway_versions_gateway_id_version_number_key ON public.gateway_versions USING btree (gateway_id, version_number);

--
-- Name: gateway_versions_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_versions_state_idx ON public.gateway_versions USING btree (state);

--
-- Name: gateway_wire_logs_attempt_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_wire_logs_attempt_created_idx ON public.gateway_wire_logs USING btree (attempt_id, created_at DESC);

--
-- Name: gateway_wire_logs_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_wire_logs_created_idx ON public.gateway_wire_logs USING btree (created_at DESC);

--
-- Name: gateway_wire_logs_gateway_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateway_wire_logs_gateway_created_idx ON public.gateway_wire_logs USING btree (gateway_id, created_at DESC);

--
-- Name: gateways_active_version_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateways_active_version_id_key ON public.gateways USING btree (active_version_id);

--
-- Name: gateways_code_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gateways_code_key ON public.gateways USING btree (code);

--
-- Name: gateways_health_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_health_state_idx ON public.gateways USING btree (health_state);

--
-- Name: gateways_kind_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_kind_idx ON public.gateways USING btree (kind);

--
-- Name: gateways_risk_class_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_risk_class_idx ON public.gateways USING btree (risk_class);

--
-- Name: gateways_status_health_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_status_health_idx ON public.gateways USING btree (status, health_state);

--
-- Name: gateways_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_status_idx ON public.gateways USING btree (status);

--
-- Name: gateways_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_trgm_search_idx ON public.gateways USING gin (code public.gin_trgm_ops, name public.gin_trgm_ops, operator public.gin_trgm_ops);

--
-- Name: gateways_verification_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gateways_verification_state_idx ON public.gateways USING btree (verification_state);

--
-- Name: gl_accounts_account_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gl_accounts_account_type_idx ON public.gl_accounts USING btree (account_type);

--
-- Name: gl_accounts_active_merchant_currency_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gl_accounts_active_merchant_currency_idx ON public.gl_accounts USING btree (account_type, owner_id, currency) WHERE ((owner_id IS NOT NULL) AND (lifecycle_status = 'ACTIVE'::text));

--
-- Name: gl_accounts_gateway_id_env_credential_set_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gl_accounts_gateway_id_env_credential_set_id_key ON public.gl_accounts USING btree (gateway_id, env, credential_set_id);

--
-- Name: gl_accounts_gateway_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gl_accounts_gateway_id_idx ON public.gl_accounts USING btree (gateway_id);

--
-- Name: gl_accounts_global_singleton_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gl_accounts_global_singleton_key ON public.gl_accounts USING btree (account_type, currency) WHERE ((owner_id IS NULL) AND (gateway_id IS NULL) AND (credential_set_id IS NULL) AND (env IS NULL));

--
-- Name: gl_accounts_owner_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gl_accounts_owner_id_idx ON public.gl_accounts USING btree (owner_id);

--
-- Name: gl_accounts_seed_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX gl_accounts_seed_key_key ON public.gl_accounts USING btree (seed_key);

--
-- Name: gl_shard_checkpoints_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gl_shard_checkpoints_status_idx ON public.gl_shard_checkpoints USING btree (status) WHERE (status <> 'OK'::text);

--
-- Name: gl_shard_repairs_shard_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX gl_shard_repairs_shard_idx ON public.gl_shard_repairs USING btree (gl_account_id, shard_id, created_at);

--
-- Name: idempotency_records_expires_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idempotency_records_expires_idx ON public.idempotency_records USING btree (expires_at);

--
-- Name: idx_academy_certificates_status_expiry; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_academy_certificates_status_expiry ON public.academy_certificates USING btree (status, expires_at);

--
-- Name: idx_academy_certificates_user_track; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_academy_certificates_user_track ON public.academy_certificates USING btree (user_id, track_id);

--
-- Name: idx_access_tokens_env_revoked; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_access_tokens_env_revoked ON public.access_tokens USING btree (env, revoked_at);

--
-- Name: idx_aml_case_evidence_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_aml_case_evidence_case ON public.aml_case_evidence USING btree (aml_case_id);

--
-- Name: idx_aml_case_evidence_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_aml_case_evidence_object ON public.aml_case_evidence USING btree (storage_object_id);

--
-- Name: idx_assets_storage_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_assets_storage_object ON public.assets USING btree (storage_object_id);

--
-- Name: idx_dispute_attachments_dispute; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_dispute_attachments_dispute ON public.dispute_attachments USING btree (dispute_id);

--
-- Name: idx_dispute_attachments_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_dispute_attachments_object ON public.dispute_attachments USING btree (storage_object_id);

--
-- Name: idx_gateway_wire_logs_provider_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_gateway_wire_logs_provider_created ON public.gateway_wire_logs USING btree (provider_source, provider_environment, created_at DESC);

--
-- Name: idx_gateways_provider_classification; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_gateways_provider_classification ON public.gateways USING btree (provider_source, provider_environment, status);

--
-- Name: idx_kyb_documents_storage_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kyb_documents_storage_object ON public.kyb_documents USING btree (storage_object_id);

--
-- Name: idx_merchant_report_asset_bundles_storage_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_merchant_report_asset_bundles_storage_object ON public.merchant_report_asset_bundles USING btree (storage_object_id);

--
-- Name: idx_notifications_queued_login_mfa_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_notifications_queued_login_mfa_user ON public.notifications USING btree (recipient_user_id) WHERE ((status = 'QUEUED'::public."NotificationStatus") AND (template_code = 'LOGIN_MFA'::text));

--
-- Name: idx_payment_links_env_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payment_links_env_created ON public.payment_links USING btree (env, created_at DESC);

--
-- Name: idx_rail_routes_provider_classification; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rail_routes_provider_classification ON public.rail_routes USING btree (provider_source, provider_environment, status);

--
-- Name: idx_reconciliation_runs_storage_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reconciliation_runs_storage_object ON public.reconciliation_runs USING btree (storage_object_id);

--
-- Name: idx_reg_report_outputs_storage_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reg_report_outputs_storage_object ON public.regulatory_report_outputs USING btree (storage_object_id);

--
-- Name: idx_reg_report_schemas_template_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reg_report_schemas_template_object ON public.regulatory_report_schemas USING btree (template_object_id);

--
-- Name: idx_report_asset_bundles_storage_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_report_asset_bundles_storage_object ON public.report_asset_bundles USING btree (storage_object_id);

--
-- Name: idx_report_asset_entries_object; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_report_asset_entries_object ON public.report_asset_bundle_entries USING btree (storage_object_id);

--
-- Name: idx_sandbox_sync_audit_merchant_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_sandbox_sync_audit_merchant_created ON public.sandbox_sync_audits USING btree (merchant_id, created_at DESC);

--
-- Name: idx_sandbox_sync_audit_type_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_sandbox_sync_audit_type_created ON public.sandbox_sync_audits USING btree (sync_type, created_at DESC);

--
-- Name: idx_storage_access_logs_action_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_access_logs_action_time ON public.storage_object_access_logs USING btree (action, occurred_at DESC);

--
-- Name: idx_storage_access_logs_actor_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_access_logs_actor_time ON public.storage_object_access_logs USING btree (actor_id, occurred_at DESC);

--
-- Name: idx_storage_access_logs_allowed_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_access_logs_allowed_time ON public.storage_object_access_logs USING btree (allowed, occurred_at DESC);

--
-- Name: idx_storage_access_logs_object_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_access_logs_object_time ON public.storage_object_access_logs USING btree (object_id, occurred_at DESC);

--
-- Name: idx_storage_access_logs_plane_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_access_logs_plane_time ON public.storage_object_access_logs USING btree (execution_plane, occurred_at DESC);

--
-- Name: idx_storage_object_locks_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_object_locks_active ON public.storage_object_locks USING btree (object_id) WHERE (released_at IS NULL);

--
-- Name: idx_storage_object_locks_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_object_locks_lookup ON public.storage_object_locks USING btree (holder_type, holder_id) WHERE (released_at IS NULL);

--
-- Name: idx_storage_object_locks_plane_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_object_locks_plane_active ON public.storage_object_locks USING btree (execution_plane, object_id) WHERE (released_at IS NULL);

--
-- Name: idx_storage_objects_active_gc; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_active_gc ON public.storage_objects USING btree (status, gc_eligible_at) WHERE ((status = 'ACTIVE'::public."StorageObjectStatus") AND (gc_eligible_at IS NOT NULL) AND (legal_hold = false));

--
-- Name: idx_storage_objects_bucket_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_bucket_created ON public.storage_objects USING btree (bucket, created_at DESC);

--
-- Name: idx_storage_objects_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_created_at ON public.storage_objects USING btree (created_at DESC);

--
-- Name: idx_storage_objects_filename_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_filename_trgm ON public.storage_objects USING gin (original_filename public.gin_trgm_ops);

--
-- Name: idx_storage_objects_kek_rotation; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_kek_rotation ON public.storage_objects USING btree (kek_key_version, status) WHERE (status <> 'PURGED'::public."StorageObjectStatus");

--
-- Name: idx_storage_objects_key_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_key_trgm ON public.storage_objects USING gin (storage_key public.gin_trgm_ops);

--
-- Name: idx_storage_objects_legal_hold_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_legal_hold_created ON public.storage_objects USING btree (legal_hold, created_at DESC);

--
-- Name: idx_storage_objects_ns_merchant_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_ns_merchant_status ON public.storage_objects USING btree (namespace, owner_merchant_id, status);

--
-- Name: idx_storage_objects_owner_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_owner_created ON public.storage_objects USING btree (owner_merchant_id, created_at DESC);

--
-- Name: idx_storage_objects_plane_ns_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_plane_ns_status ON public.storage_objects USING btree (execution_plane, namespace, status);

--
-- Name: idx_storage_objects_plane_status_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_plane_status_created ON public.storage_objects USING btree (execution_plane, status, created_at);

--
-- Name: idx_storage_objects_scrub_queue; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_scrub_queue ON public.storage_objects USING btree (status, last_scrubbed_at NULLS FIRST) WHERE (status = 'ACTIVE'::public."StorageObjectStatus");

--
-- Name: idx_storage_objects_sha256; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_sha256 ON public.storage_objects USING btree (sha256_hex);

--
-- Name: idx_storage_objects_staging_gc; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_staging_gc ON public.storage_objects USING btree (status, staging_expires_at) WHERE (status = ANY (ARRAY['STAGING'::public."StorageObjectStatus", 'QUARANTINE_REJECTED'::public."StorageObjectStatus"]));

--
-- Name: idx_storage_objects_status_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_storage_objects_status_created ON public.storage_objects USING btree (status, created_at DESC);

--
-- Name: inbound_event_dedupe_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX inbound_event_dedupe_created_idx ON public.inbound_event_dedupe USING btree (created_at);

--
-- Name: inbound_events_attempt_id_received_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX inbound_events_attempt_id_received_at_idx ON public.inbound_events USING btree (attempt_id, received_at);

--
-- Name: inbound_events_channel_id_dedupe_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX inbound_events_channel_id_dedupe_key_key ON public.inbound_events USING btree (channel_id, dedupe_key);

--
-- Name: inbound_events_gateway_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX inbound_events_gateway_id_idx ON public.inbound_events USING btree (gateway_id);

--
-- Name: inbound_events_processed_at_claimed_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX inbound_events_processed_at_claimed_at_idx ON public.inbound_events USING btree (processed_at, claimed_at);

--
-- Name: inbound_events_received_at_brin_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX inbound_events_received_at_brin_idx ON public.inbound_events USING brin (received_at);

--
-- Name: inbound_events_unprocessed_partial_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX inbound_events_unprocessed_partial_idx ON public.inbound_events USING btree (received_at) INCLUDE (id, channel_id, gateway_id, attempt_id) WHERE (processed_at IS NULL);

--
-- Name: incident_action_items_incident_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incident_action_items_incident_id_status_idx ON public.incident_action_items USING btree (incident_id, status);

--
-- Name: incident_action_items_owner_user_id_status_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incident_action_items_owner_user_id_status_due_at_idx ON public.incident_action_items USING btree (owner_user_id, status, due_at);

--
-- Name: incident_communications_incident_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incident_communications_incident_id_created_at_idx ON public.incident_communications USING btree (incident_id, created_at);

--
-- Name: incident_links_incident_id_link_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incident_links_incident_id_link_type_idx ON public.incident_links USING btree (incident_id, link_type);

--
-- Name: incident_responders_incident_id_released_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incident_responders_incident_id_released_at_idx ON public.incident_responders USING btree (incident_id, released_at);

--
-- Name: incident_timeline_entries_incident_id_occurred_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incident_timeline_entries_incident_id_occurred_at_idx ON public.incident_timeline_entries USING btree (incident_id, occurred_at);

--
-- Name: incidents_category_detected_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incidents_category_detected_at_idx ON public.incidents USING btree (category, detected_at);

--
-- Name: incidents_detected_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incidents_detected_at_idx ON public.incidents USING btree (detected_at);

--
-- Name: incidents_reference_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX incidents_reference_key ON public.incidents USING btree (reference);

--
-- Name: incidents_status_severity_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX incidents_status_severity_idx ON public.incidents USING btree (status, severity);

--
-- Name: join_requests_assigned_reviewer_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_assigned_reviewer_id_idx ON public.join_requests USING btree (assigned_reviewer_id);

--
-- Name: join_requests_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_merchant_id_idx ON public.join_requests USING btree (merchant_id);

--
-- Name: join_requests_proposed_risk_tier_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_proposed_risk_tier_idx ON public.join_requests USING btree (proposed_risk_tier);

--
-- Name: join_requests_sla_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_sla_due_at_idx ON public.join_requests USING btree (sla_due_at);

--
-- Name: join_requests_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_status_created_at_idx ON public.join_requests USING btree (status, created_at);

--
-- Name: join_requests_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_status_idx ON public.join_requests USING btree (status);

--
-- Name: join_requests_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX join_requests_trgm_search_idx ON public.join_requests USING gin (decision_reason_code public.gin_trgm_ops, decision_notes public.gin_trgm_ops);

--
-- Name: journal_entries_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_entries_created_at_idx ON public.journal_entries USING btree (created_at) INCLUDE (id, ref_type, ref_id);

--
-- Name: journal_entries_ref_type_ref_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX journal_entries_ref_type_ref_id_key ON public.journal_entries USING btree (ref_type, ref_id);

--
-- Name: journal_entries_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_entries_trgm_search_idx ON public.journal_entries USING gin (ref_id public.gin_trgm_ops, description public.gin_trgm_ops);

--
-- Name: journal_lines_created_brin_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_created_brin_idx ON ONLY public.journal_lines USING brin (created_at);

--
-- Name: journal_lines_2023_01_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_01_created_at_idx ON public.journal_lines_2023_01 USING brin (created_at);

--
-- Name: journal_lines_entry_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_entry_id_created_at_idx ON ONLY public.journal_lines USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_01_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_01 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_account_id_cov_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_account_id_cov_idx ON ONLY public.journal_lines USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_01_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_01_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_01 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_shard_seq_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_shard_seq_idx ON ONLY public.journal_lines USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_01_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_01 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_02_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_02_created_at_idx ON public.journal_lines_2023_02 USING brin (created_at);

--
-- Name: journal_lines_2023_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_02_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_02 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_02_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_02_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_02 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_02_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_02 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_03_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_03_created_at_idx ON public.journal_lines_2023_03 USING brin (created_at);

--
-- Name: journal_lines_2023_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_03_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_03 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_03_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_03_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_03 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_03_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_03 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_04_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_04_created_at_idx ON public.journal_lines_2023_04 USING brin (created_at);

--
-- Name: journal_lines_2023_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_04_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_04 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_04_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_04_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_04 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_04_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_04 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_05_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_05_created_at_idx ON public.journal_lines_2023_05 USING brin (created_at);

--
-- Name: journal_lines_2023_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_05_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_05 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_05_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_05_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_05 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_05_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_05 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_06_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_06_created_at_idx ON public.journal_lines_2023_06 USING brin (created_at);

--
-- Name: journal_lines_2023_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_06_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_06 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_06_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_06_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_06 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_06_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_06 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_07_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_07_created_at_idx ON public.journal_lines_2023_07 USING brin (created_at);

--
-- Name: journal_lines_2023_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_07_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_07 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_07_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_07_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_07 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_07_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_07 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_08_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_08_created_at_idx ON public.journal_lines_2023_08 USING brin (created_at);

--
-- Name: journal_lines_2023_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_08_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_08 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_08_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_08_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_08 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_08_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_08 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_09_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_09_created_at_idx ON public.journal_lines_2023_09 USING brin (created_at);

--
-- Name: journal_lines_2023_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_09_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_09 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_09_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_09_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_09 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_09_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_09 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_10_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_10_created_at_idx ON public.journal_lines_2023_10 USING brin (created_at);

--
-- Name: journal_lines_2023_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_10_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_10 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_10_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_10_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_10 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_10_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_10 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_11_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_11_created_at_idx ON public.journal_lines_2023_11 USING brin (created_at);

--
-- Name: journal_lines_2023_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_11_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_11 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_11_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_11_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_11 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_11_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_11 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2023_12_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_12_created_at_idx ON public.journal_lines_2023_12 USING brin (created_at);

--
-- Name: journal_lines_2023_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_12_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2023_12 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2023_12_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_12_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2023_12 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2023_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2023_12_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2023_12 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_01_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_01_created_at_idx ON public.journal_lines_2024_01 USING brin (created_at);

--
-- Name: journal_lines_2024_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_01_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_01 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_01_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_01_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_01 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_01_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_01 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_02_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_02_created_at_idx ON public.journal_lines_2024_02 USING brin (created_at);

--
-- Name: journal_lines_2024_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_02_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_02 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_02_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_02_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_02 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_02_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_02 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_03_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_03_created_at_idx ON public.journal_lines_2024_03 USING brin (created_at);

--
-- Name: journal_lines_2024_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_03_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_03 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_03_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_03_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_03 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_03_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_03 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_04_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_04_created_at_idx ON public.journal_lines_2024_04 USING brin (created_at);

--
-- Name: journal_lines_2024_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_04_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_04 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_04_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_04_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_04 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_04_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_04 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_05_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_05_created_at_idx ON public.journal_lines_2024_05 USING brin (created_at);

--
-- Name: journal_lines_2024_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_05_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_05 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_05_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_05_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_05 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_05_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_05 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_06_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_06_created_at_idx ON public.journal_lines_2024_06 USING brin (created_at);

--
-- Name: journal_lines_2024_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_06_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_06 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_06_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_06_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_06 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_06_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_06 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_07_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_07_created_at_idx ON public.journal_lines_2024_07 USING brin (created_at);

--
-- Name: journal_lines_2024_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_07_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_07 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_07_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_07_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_07 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_07_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_07 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_08_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_08_created_at_idx ON public.journal_lines_2024_08 USING brin (created_at);

--
-- Name: journal_lines_2024_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_08_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_08 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_08_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_08_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_08 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_08_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_08 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_09_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_09_created_at_idx ON public.journal_lines_2024_09 USING brin (created_at);

--
-- Name: journal_lines_2024_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_09_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_09 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_09_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_09_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_09 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_09_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_09 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_10_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_10_created_at_idx ON public.journal_lines_2024_10 USING brin (created_at);

--
-- Name: journal_lines_2024_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_10_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_10 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_10_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_10_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_10 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_10_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_10 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_11_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_11_created_at_idx ON public.journal_lines_2024_11 USING brin (created_at);

--
-- Name: journal_lines_2024_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_11_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_11 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_11_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_11_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_11 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_11_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_11 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2024_12_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_12_created_at_idx ON public.journal_lines_2024_12 USING brin (created_at);

--
-- Name: journal_lines_2024_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_12_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2024_12 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2024_12_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_12_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2024_12 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2024_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2024_12_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2024_12 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_01_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_01_created_at_idx ON public.journal_lines_2025_01 USING brin (created_at);

--
-- Name: journal_lines_2025_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_01_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_01 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_01_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_01_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_01 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_01_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_01 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_02_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_02_created_at_idx ON public.journal_lines_2025_02 USING brin (created_at);

--
-- Name: journal_lines_2025_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_02_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_02 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_02_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_02_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_02 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_02_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_02 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_03_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_03_created_at_idx ON public.journal_lines_2025_03 USING brin (created_at);

--
-- Name: journal_lines_2025_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_03_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_03 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_03_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_03_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_03 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_03_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_03 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_04_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_04_created_at_idx ON public.journal_lines_2025_04 USING brin (created_at);

--
-- Name: journal_lines_2025_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_04_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_04 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_04_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_04_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_04 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_04_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_04 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_05_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_05_created_at_idx ON public.journal_lines_2025_05 USING brin (created_at);

--
-- Name: journal_lines_2025_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_05_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_05 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_05_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_05_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_05 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_05_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_05 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_06_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_06_created_at_idx ON public.journal_lines_2025_06 USING brin (created_at);

--
-- Name: journal_lines_2025_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_06_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_06 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_06_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_06_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_06 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_06_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_06 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_07_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_07_created_at_idx ON public.journal_lines_2025_07 USING brin (created_at);

--
-- Name: journal_lines_2025_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_07_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_07 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_07_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_07_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_07 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_07_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_07 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_08_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_08_created_at_idx ON public.journal_lines_2025_08 USING brin (created_at);

--
-- Name: journal_lines_2025_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_08_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_08 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_08_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_08_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_08 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_08_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_08 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_09_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_09_created_at_idx ON public.journal_lines_2025_09 USING brin (created_at);

--
-- Name: journal_lines_2025_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_09_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_09 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_09_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_09_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_09 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_09_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_09 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_10_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_10_created_at_idx ON public.journal_lines_2025_10 USING brin (created_at);

--
-- Name: journal_lines_2025_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_10_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_10 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_10_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_10_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_10 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_10_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_10 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_11_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_11_created_at_idx ON public.journal_lines_2025_11 USING brin (created_at);

--
-- Name: journal_lines_2025_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_11_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_11 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_11_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_11_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_11 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_11_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_11 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2025_12_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_12_created_at_idx ON public.journal_lines_2025_12 USING brin (created_at);

--
-- Name: journal_lines_2025_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_12_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2025_12 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2025_12_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_12_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2025_12 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2025_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2025_12_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2025_12 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_01_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_01_created_at_idx ON public.journal_lines_2026_01 USING brin (created_at);

--
-- Name: journal_lines_2026_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_01_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_01 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_01_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_01_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_01 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_01_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_01 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_02_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_02_created_at_idx ON public.journal_lines_2026_02 USING brin (created_at);

--
-- Name: journal_lines_2026_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_02_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_02 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_02_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_02_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_02 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_02_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_02 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_03_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_03_created_at_idx ON public.journal_lines_2026_03 USING brin (created_at);

--
-- Name: journal_lines_2026_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_03_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_03 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_03_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_03_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_03 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_03_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_03 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_04_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_04_created_at_idx ON public.journal_lines_2026_04 USING brin (created_at);

--
-- Name: journal_lines_2026_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_04_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_04 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_04_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_04_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_04 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_04_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_04 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_05_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_05_created_at_idx ON public.journal_lines_2026_05 USING brin (created_at);

--
-- Name: journal_lines_2026_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_05_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_05 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_05_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_05_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_05 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_05_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_05 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_06_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_06_created_at_idx ON public.journal_lines_2026_06 USING brin (created_at);

--
-- Name: journal_lines_2026_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_06_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_06 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_06_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_06_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_06 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_06_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_06 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_07_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_07_created_at_idx ON public.journal_lines_2026_07 USING brin (created_at);

--
-- Name: journal_lines_2026_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_07_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_07 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_07_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_07_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_07 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_07_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_07 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_08_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_08_created_at_idx ON public.journal_lines_2026_08 USING brin (created_at);

--
-- Name: journal_lines_2026_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_08_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_08 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_08_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_08_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_08 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_08_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_08 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_09_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_09_created_at_idx ON public.journal_lines_2026_09 USING brin (created_at);

--
-- Name: journal_lines_2026_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_09_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_09 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_09_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_09_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_09 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_09_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_09 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_10_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_10_created_at_idx ON public.journal_lines_2026_10 USING brin (created_at);

--
-- Name: journal_lines_2026_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_10_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_10 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_10_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_10_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_10 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_10_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_10 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_11_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_11_created_at_idx ON public.journal_lines_2026_11 USING brin (created_at);

--
-- Name: journal_lines_2026_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_11_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_11 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_11_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_11_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_11 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_11_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_11 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2026_12_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_12_created_at_idx ON public.journal_lines_2026_12 USING brin (created_at);

--
-- Name: journal_lines_2026_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_12_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2026_12 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2026_12_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_12_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2026_12 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2026_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2026_12_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2026_12 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_01_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_01_created_at_idx ON public.journal_lines_2027_01 USING brin (created_at);

--
-- Name: journal_lines_2027_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_01_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_01 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_01_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_01_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_01 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_01_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_01 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_02_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_02_created_at_idx ON public.journal_lines_2027_02 USING brin (created_at);

--
-- Name: journal_lines_2027_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_02_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_02 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_02_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_02_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_02 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_02_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_02 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_03_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_03_created_at_idx ON public.journal_lines_2027_03 USING brin (created_at);

--
-- Name: journal_lines_2027_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_03_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_03 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_03_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_03_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_03 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_03_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_03 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_04_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_04_created_at_idx ON public.journal_lines_2027_04 USING brin (created_at);

--
-- Name: journal_lines_2027_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_04_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_04 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_04_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_04_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_04 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_04_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_04 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_05_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_05_created_at_idx ON public.journal_lines_2027_05 USING brin (created_at);

--
-- Name: journal_lines_2027_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_05_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_05 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_05_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_05_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_05 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_05_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_05 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_06_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_06_created_at_idx ON public.journal_lines_2027_06 USING brin (created_at);

--
-- Name: journal_lines_2027_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_06_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_06 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_06_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_06_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_06 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_06_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_06 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_07_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_07_created_at_idx ON public.journal_lines_2027_07 USING brin (created_at);

--
-- Name: journal_lines_2027_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_07_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_07 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_07_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_07_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_07 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_07_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_07 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_08_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_08_created_at_idx ON public.journal_lines_2027_08 USING brin (created_at);

--
-- Name: journal_lines_2027_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_08_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_08 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_08_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_08_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_08 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_08_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_08 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_09_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_09_created_at_idx ON public.journal_lines_2027_09 USING brin (created_at);

--
-- Name: journal_lines_2027_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_09_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_09 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_09_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_09_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_09 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_09_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_09 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_10_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_10_created_at_idx ON public.journal_lines_2027_10 USING brin (created_at);

--
-- Name: journal_lines_2027_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_10_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_10 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_10_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_10_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_10 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_10_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_10 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_11_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_11_created_at_idx ON public.journal_lines_2027_11 USING brin (created_at);

--
-- Name: journal_lines_2027_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_11_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_11 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_11_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_11_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_11 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_11_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_11 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2027_12_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_12_created_at_idx ON public.journal_lines_2027_12 USING brin (created_at);

--
-- Name: journal_lines_2027_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_12_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2027_12 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2027_12_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_12_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2027_12 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2027_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2027_12_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2027_12 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_01_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_01_created_at_idx ON public.journal_lines_2028_01 USING brin (created_at);

--
-- Name: journal_lines_2028_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_01_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_01 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_01_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_01_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_01 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_01_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_01 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_02_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_02_created_at_idx ON public.journal_lines_2028_02 USING brin (created_at);

--
-- Name: journal_lines_2028_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_02_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_02 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_02_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_02_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_02 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_02_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_02 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_03_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_03_created_at_idx ON public.journal_lines_2028_03 USING brin (created_at);

--
-- Name: journal_lines_2028_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_03_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_03 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_03_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_03_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_03 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_03_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_03 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_04_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_04_created_at_idx ON public.journal_lines_2028_04 USING brin (created_at);

--
-- Name: journal_lines_2028_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_04_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_04 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_04_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_04_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_04 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_04_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_04 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_05_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_05_created_at_idx ON public.journal_lines_2028_05 USING brin (created_at);

--
-- Name: journal_lines_2028_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_05_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_05 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_05_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_05_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_05 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_05_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_05 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_06_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_06_created_at_idx ON public.journal_lines_2028_06 USING brin (created_at);

--
-- Name: journal_lines_2028_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_06_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_06 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_06_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_06_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_06 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_06_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_06 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_07_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_07_created_at_idx ON public.journal_lines_2028_07 USING brin (created_at);

--
-- Name: journal_lines_2028_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_07_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_07 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_07_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_07_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_07 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_07_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_07 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_08_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_08_created_at_idx ON public.journal_lines_2028_08 USING brin (created_at);

--
-- Name: journal_lines_2028_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_08_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_08 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_08_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_08_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_08 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_08_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_08 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_09_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_09_created_at_idx ON public.journal_lines_2028_09 USING brin (created_at);

--
-- Name: journal_lines_2028_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_09_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_09 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_09_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_09_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_09 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_09_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_09 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_10_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_10_created_at_idx ON public.journal_lines_2028_10 USING brin (created_at);

--
-- Name: journal_lines_2028_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_10_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_10 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_10_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_10_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_10 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_10_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_10 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_2028_11_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_11_created_at_idx ON public.journal_lines_2028_11 USING brin (created_at);

--
-- Name: journal_lines_2028_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_11_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_2028_11 USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_2028_11_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_11_gl_account_id_created_at_direction_am_idx ON public.journal_lines_2028_11 USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_2028_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_2028_11_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_2028_11 USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: journal_lines_default_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_default_created_at_idx ON public.journal_lines_default USING brin (created_at);

--
-- Name: journal_lines_default_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_default_entry_id_created_at_gl_account_id_dir_idx ON public.journal_lines_default USING btree (entry_id, created_at) INCLUDE (gl_account_id, direction, amount, id);

--
-- Name: journal_lines_default_gl_account_id_created_at_direction_am_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_default_gl_account_id_created_at_direction_am_idx ON public.journal_lines_default USING btree (gl_account_id, created_at) INCLUDE (direction, amount, entry_id, id);

--
-- Name: journal_lines_default_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX journal_lines_default_gl_account_id_shard_id_shard_seq_dire_idx ON public.journal_lines_default USING btree (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount);

--
-- Name: kyb_documents_clean_rescan_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_clean_rescan_idx ON public.kyb_documents USING btree (av_scanned_at) WHERE (av_status = 'CLEAN'::public."AvStatus");

--
-- Name: kyb_documents_doc_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_doc_type_idx ON public.kyb_documents USING btree (doc_type);

--
-- Name: kyb_documents_expires_on_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_expires_on_idx ON public.kyb_documents USING btree (expires_on);

--
-- Name: kyb_documents_join_request_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_join_request_id_idx ON public.kyb_documents USING btree (join_request_id);

--
-- Name: kyb_documents_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_merchant_id_idx ON public.kyb_documents USING btree (merchant_id);

--
-- Name: kyb_documents_merchant_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_merchant_id_status_idx ON public.kyb_documents USING btree (merchant_id, status);

--
-- Name: kyb_documents_pending_scan_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_pending_scan_idx ON public.kyb_documents USING btree (av_next_scan_at, created_at) WHERE (av_status = 'PENDING'::public."AvStatus");

--
-- Name: kyb_documents_reviewed_by_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_reviewed_by_idx ON public.kyb_documents USING btree (reviewed_by);

--
-- Name: kyb_documents_sha256_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_sha256_idx ON public.kyb_documents USING btree (sha256);

--
-- Name: kyb_documents_status_av_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_status_av_status_created_at_idx ON public.kyb_documents USING btree (status, av_status, created_at);

--
-- Name: kyb_documents_trgm_file_name_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_trgm_file_name_idx ON public.kyb_documents USING gin (original_file_name public.gin_trgm_ops);

--
-- Name: kyb_documents_uploaded_by_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_documents_uploaded_by_idx ON public.kyb_documents USING btree (uploaded_by);

--
-- Name: kyb_revalidation_requests_document_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_revalidation_requests_document_id_idx ON public.kyb_revalidation_requests USING btree (document_id);

--
-- Name: kyb_revalidation_requests_fulfilled_document_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX kyb_revalidation_requests_fulfilled_document_id_key ON public.kyb_revalidation_requests USING btree (fulfilled_document_id);

--
-- Name: kyb_revalidation_requests_join_request_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_revalidation_requests_join_request_id_idx ON public.kyb_revalidation_requests USING btree (join_request_id);

--
-- Name: kyb_revalidation_requests_merchant_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_revalidation_requests_merchant_id_status_idx ON public.kyb_revalidation_requests USING btree (merchant_id, status);

--
-- Name: kyb_revalidation_requests_requested_by_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_revalidation_requests_requested_by_idx ON public.kyb_revalidation_requests USING btree (requested_by);

--
-- Name: kyb_revalidation_requests_status_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX kyb_revalidation_requests_status_due_at_idx ON public.kyb_revalidation_requests USING btree (status, due_at);

--
-- Name: manual_instructions_rail_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX manual_instructions_rail_id_key ON public.manual_instructions USING btree (rail_id);

--
-- Name: merchant_events_default_dedupe_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_events_default_dedupe_idx ON public.merchant_events_default USING btree (event_type, ((payload_json ->> 'id'::text)), created_at);

--
-- Name: merchant_events_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_events_merchant_id_idx ON ONLY public.merchant_events USING btree (merchant_id, id);

--
-- Name: merchant_events_default_merchant_id_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_events_default_merchant_id_id_idx ON public.merchant_events_default USING btree (merchant_id, id);

--
-- Name: merchant_report_asset_bundles_merchant_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_report_asset_bundles_merchant_created_idx ON public.merchant_report_asset_bundles USING btree (merchant_id, created_at DESC);

--
-- Name: merchant_report_asset_bundles_merchant_sha_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX merchant_report_asset_bundles_merchant_sha_key ON public.merchant_report_asset_bundles USING btree (merchant_id, bundle_sha256);

--
-- Name: merchant_report_chrome_specs_merchant_code_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX merchant_report_chrome_specs_merchant_code_version_key ON public.merchant_report_chrome_specs USING btree (merchant_id, code, version);

--
-- Name: merchant_report_chrome_specs_merchant_type_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_report_chrome_specs_merchant_type_status_idx ON public.merchant_report_chrome_specs USING btree (merchant_id, chrome_type, status, is_default_for_merchant);

--
-- Name: merchant_report_chrome_specs_one_default_per_merchant_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX merchant_report_chrome_specs_one_default_per_merchant_type_idx ON public.merchant_report_chrome_specs USING btree (merchant_id, chrome_type) WHERE ((is_default_for_merchant = true) AND (status = 'PUBLISHED'::public."ReportSpecStatus"));

--
-- Name: merchant_report_execution_audit_merchant_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_report_execution_audit_merchant_created_idx ON public.merchant_report_execution_audit USING btree (merchant_id, created_at DESC);

--
-- Name: merchant_report_execution_audit_spec_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_report_execution_audit_spec_created_idx ON public.merchant_report_execution_audit USING btree (merchant_spec_id, created_at DESC);

--
-- Name: merchant_report_rate_events_merchant_action_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_report_rate_events_merchant_action_created_idx ON public.merchant_report_rate_events USING btree (merchant_id, action, created_at DESC);

--
-- Name: merchant_report_specs_merchant_code_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX merchant_report_specs_merchant_code_version_key ON public.merchant_report_specs USING btree (merchant_id, code, version);

--
-- Name: merchant_report_specs_merchant_latest_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX merchant_report_specs_merchant_latest_key ON public.merchant_report_specs USING btree (merchant_id, code) WHERE (is_latest_published = true);

--
-- Name: merchant_report_specs_merchant_published_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_report_specs_merchant_published_idx ON public.merchant_report_specs USING btree (merchant_id, status, is_latest_published);

--
-- Name: merchant_webhook_deliveries_due_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_webhook_deliveries_due_idx ON public.merchant_webhook_deliveries USING btree (next_attempt_at) WHERE (status = 'PENDING'::text);

--
-- Name: merchant_webhook_deliveries_endpoint_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_webhook_deliveries_endpoint_id_created_at_idx ON public.merchant_webhook_deliveries USING btree (endpoint_id, created_at);

--
-- Name: merchant_webhook_deliveries_endpoint_id_event_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX merchant_webhook_deliveries_endpoint_id_event_id_key ON public.merchant_webhook_deliveries USING btree (endpoint_id, event_id);

--
-- Name: merchant_webhook_deliveries_merchant_id_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_webhook_deliveries_merchant_id_status_created_at_idx ON public.merchant_webhook_deliveries USING btree (merchant_id, status, created_at);

--
-- Name: merchant_webhook_endpoints_application_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_webhook_endpoints_application_id_status_idx ON public.merchant_webhook_endpoints USING btree (application_id, status);

--
-- Name: merchant_webhook_endpoints_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchant_webhook_endpoints_merchant_id_idx ON public.merchant_webhook_endpoints USING btree (merchant_id);

--
-- Name: merchants_contact_email_bidx_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_contact_email_bidx_idx ON public.merchants USING btree (contact_email_bidx) WHERE (contact_email_bidx IS NOT NULL);

--
-- Name: merchants_contact_email_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_contact_email_idx ON public.merchants USING btree (contact_email);

--
-- Name: merchants_contact_phone_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_contact_phone_idx ON public.merchants USING btree (contact_phone);

--
-- Name: merchants_kyb_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_kyb_status_idx ON public.merchants USING btree (kyb_status);

--
-- Name: merchants_kyb_status_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_kyb_status_status_idx ON public.merchants USING btree (kyb_status, status);

--
-- Name: merchants_next_kyb_review_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_next_kyb_review_at_idx ON public.merchants USING btree (next_kyb_review_at);

--
-- Name: merchants_payout_account_hash_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_payout_account_hash_idx ON public.merchants USING btree (payout_account_hash);

--
-- Name: merchants_registration_no_bidx_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_registration_no_bidx_idx ON public.merchants USING btree (registration_no_bidx) WHERE (registration_no_bidx IS NOT NULL);

--
-- Name: merchants_registration_no_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_registration_no_idx ON public.merchants USING btree (registration_no);

--
-- Name: merchants_risk_tier_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_risk_tier_idx ON public.merchants USING btree (risk_tier);

--
-- Name: merchants_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_status_created_at_idx ON public.merchants USING btree (status, created_at);

--
-- Name: merchants_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_status_idx ON public.merchants USING btree (status);

--
-- Name: merchants_tax_id_bidx_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_tax_id_bidx_idx ON public.merchants USING btree (tax_id_bidx) WHERE (tax_id_bidx IS NOT NULL);

--
-- Name: merchants_tax_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_tax_id_idx ON public.merchants USING btree (tax_id);

--
-- Name: merchants_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX merchants_trgm_search_idx ON public.merchants USING gin (legal_name public.gin_trgm_ops, trade_name public.gin_trgm_ops, display_name public.gin_trgm_ops, contact_email public.gin_trgm_ops, contact_phone public.gin_trgm_ops, tax_id public.gin_trgm_ops, registration_no public.gin_trgm_ops);

--
-- Name: mfa_challenges_expires_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX mfa_challenges_expires_at_idx ON public.mfa_challenges USING btree (expires_at);

--
-- Name: mfa_challenges_purpose_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX mfa_challenges_purpose_idx ON public.mfa_challenges USING btree (purpose);

--
-- Name: mfa_challenges_user_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX mfa_challenges_user_id_created_at_idx ON public.mfa_challenges USING btree (user_id, created_at);

--
-- Name: notification_templates_code_channel_lang_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX notification_templates_code_channel_lang_version_key ON public.notification_templates USING btree (code, channel, lang, version);

--
-- Name: notification_templates_code_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX notification_templates_code_idx ON public.notification_templates USING btree (code);

--
-- Name: notifications_created_at_brin_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX notifications_created_at_brin_idx ON public.notifications USING brin (created_at);

--
-- Name: notifications_event_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX notifications_event_id_key ON public.notifications USING btree (event_id);

--
-- Name: notifications_queued_partial_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX notifications_queued_partial_idx ON public.notifications USING btree (next_attempt_at) INCLUDE (id, channel, template_code) WHERE (status = 'QUEUED'::public."NotificationStatus");

--
-- Name: notifications_recipient_merchant_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX notifications_recipient_merchant_id_created_at_idx ON public.notifications USING btree (recipient_merchant_id, created_at);

--
-- Name: notifications_secret_payload_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX notifications_secret_payload_idx ON public.notifications USING btree (updated_at) WHERE ((status <> 'QUEUED'::public."NotificationStatus") AND ((payload_json ? 'codeCiphertext'::text) OR (payload_json ? 'tokenCiphertext'::text)));

--
-- Name: notifications_status_next_attempt_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX notifications_status_next_attempt_at_idx ON public.notifications USING btree (status, next_attempt_at);

--
-- Name: oauth_login_tickets_expires_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX oauth_login_tickets_expires_at_idx ON public.oauth_login_tickets USING btree (expires_at);

--
-- Name: oauth_login_tickets_token_hash_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX oauth_login_tickets_token_hash_key ON public.oauth_login_tickets USING btree (token_hash);

--
-- Name: oauth_states_expires_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX oauth_states_expires_at_idx ON public.oauth_states USING btree (expires_at);

--
-- Name: oauth_states_state_hash_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX oauth_states_state_hash_key ON public.oauth_states USING btree (state_hash);

--
-- Name: operator_case_events_case_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_case_events_case_id_created_at_idx ON public.operator_case_events USING btree (case_id, created_at);

--
-- Name: operator_case_links_case_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_case_links_case_id_idx ON public.operator_case_links USING btree (case_id);

--
-- Name: operator_case_links_case_id_link_type_target_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX operator_case_links_case_id_link_type_target_id_key ON public.operator_case_links USING btree (case_id, link_type, target_id);

--
-- Name: operator_cases_assignee_user_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_assignee_user_id_idx ON public.operator_cases USING btree (assignee_user_id);

--
-- Name: operator_cases_attempt_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_attempt_id_idx ON public.operator_cases USING btree (attempt_id);

--
-- Name: operator_cases_case_number_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX operator_cases_case_number_key ON public.operator_cases USING btree (case_number);

--
-- Name: operator_cases_case_type_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_case_type_state_idx ON public.operator_cases USING btree (case_type, state);

--
-- Name: operator_cases_created_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_created_id_idx ON public.operator_cases USING btree (created_at DESC, id DESC);

--
-- Name: operator_cases_domain_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_domain_state_idx ON public.operator_cases USING btree (domain, state);

--
-- Name: operator_cases_kind_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_kind_idx ON public.operator_cases USING btree (kind);

--
-- Name: operator_cases_open_subject_key_uniq; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX operator_cases_open_subject_key_uniq ON public.operator_cases USING btree (kind, subject_key) WHERE ((subject_key IS NOT NULL) AND (state <> 'RESOLVED'::public."OperatorCaseState"));

--
-- Name: operator_cases_priority_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_priority_idx ON public.operator_cases USING btree (priority);

--
-- Name: operator_cases_reconciliation_item_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX operator_cases_reconciliation_item_id_key ON public.operator_cases USING btree (reconciliation_item_id);

--
-- Name: operator_cases_sla_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_sla_due_at_idx ON public.operator_cases USING btree (sla_due_at);

--
-- Name: operator_cases_state_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_state_created_at_idx ON public.operator_cases USING btree (state, created_at);

--
-- Name: operator_cases_state_priority_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_state_priority_idx ON public.operator_cases USING btree (state, priority);

--
-- Name: operator_cases_subject_type_subject_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX operator_cases_subject_type_subject_id_idx ON public.operator_cases USING btree (subject_type, subject_id);

--
-- Name: outbox_events_aggregate_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX outbox_events_aggregate_id_idx ON public.outbox_events USING btree (aggregate_id);

--
-- Name: outbox_events_created_brin_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX outbox_events_created_brin_idx ON public.outbox_events USING brin (created_at);

--
-- Name: outbox_events_pending_active_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX outbox_events_pending_active_idx ON public.outbox_events USING btree (id, topic) WHERE ((processed_at IS NULL) AND (parked_at IS NULL));

--
-- Name: outbox_events_unprocessed_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX outbox_events_unprocessed_idx ON public.outbox_events USING btree (id) WHERE (processed_at IS NULL);

--
-- Name: payment_attempts_active_expiry_partial_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_active_expiry_partial_idx ON public.payment_attempts USING btree (expires_at, status) INCLUDE (id, substatus) WHERE (terminal_at IS NULL);

--
-- Name: payment_attempts_active_grace_expiry_partial_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_active_grace_expiry_partial_idx ON public.payment_attempts USING btree (grace_expires_at, status) INCLUDE (id, substatus) WHERE (terminal_at IS NULL);

--
-- Name: payment_attempts_active_poll_partial_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_active_poll_partial_idx ON public.payment_attempts USING btree (next_check_at) INCLUDE (id, status, route_id) WHERE ((next_check_at IS NOT NULL) AND (terminal_at IS NULL));

--
-- Name: payment_attempts_aml_application_cov_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_aml_application_cov_idx ON public.payment_attempts USING btree (application_id, currency, status, created_at) INCLUDE (merchant_id, total_charged_amount, requested_amount);

--
-- Name: payment_attempts_aml_merchant_cov_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_aml_merchant_cov_idx ON public.payment_attempts USING btree (merchant_id, currency, status, created_at) INCLUDE (application_id, total_charged_amount, requested_amount);

--
-- Name: payment_attempts_application_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_application_id_created_at_idx ON public.payment_attempts USING btree (application_id, created_at);

--
-- Name: payment_attempts_created_brin_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_created_brin_idx ON public.payment_attempts USING brin (created_at);

--
-- Name: payment_attempts_first_terminal_at_route_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_first_terminal_at_route_id_idx ON public.payment_attempts USING btree (first_terminal_at, route_id);

--
-- Name: payment_attempts_first_unknown_at_route_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_first_unknown_at_route_id_idx ON public.payment_attempts USING btree (first_unknown_at, route_id);

--
-- Name: payment_attempts_gateway_ref_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_gateway_ref_idx ON public.payment_attempts USING btree (gateway_reference) WHERE (gateway_reference IS NOT NULL);

--
-- Name: payment_attempts_gateway_version_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_gateway_version_id_idx ON public.payment_attempts USING btree (gateway_version_id);

--
-- Name: payment_attempts_idempotency_key_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_idempotency_key_idx ON public.payment_attempts USING btree (idempotency_key);

--
-- Name: payment_attempts_ledger_entry_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX payment_attempts_ledger_entry_id_key ON public.payment_attempts USING btree (ledger_entry_id) WHERE (ledger_entry_id IS NOT NULL);

--
-- Name: payment_attempts_link_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_link_id_created_at_idx ON public.payment_attempts USING btree (link_id, created_at);

--
-- Name: payment_attempts_link_id_idempotency_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX payment_attempts_link_id_idempotency_key_key ON public.payment_attempts USING btree (link_id, idempotency_key);

--
-- Name: payment_attempts_merchant_keyset_cov_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_merchant_keyset_cov_idx ON public.payment_attempts USING btree (merchant_id, created_at DESC, id DESC) INCLUDE (reference, status, total_charged_amount, net_merchant_amount, currency, rail_id);

--
-- Name: payment_attempts_merchant_rail_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_merchant_rail_idx ON public.payment_attempts USING btree (merchant_id, rail_id);

--
-- Name: payment_attempts_network_ref_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_network_ref_idx ON public.payment_attempts USING btree (network_reference) WHERE (network_reference IS NOT NULL);

--
-- Name: payment_attempts_provider_ref_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_provider_ref_idx ON public.payment_attempts USING btree (provider_reference) WHERE (provider_reference IS NOT NULL);

--
-- Name: payment_attempts_rail_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_rail_id_created_at_idx ON public.payment_attempts USING btree (rail_id, created_at);

--
-- Name: payment_attempts_reference_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX payment_attempts_reference_key ON public.payment_attempts USING btree (reference);

--
-- Name: payment_attempts_route_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_route_id_status_idx ON public.payment_attempts USING btree (route_id, status);

--
-- Name: payment_attempts_search_recency_cov_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_search_recency_cov_idx ON public.payment_attempts USING btree (created_at DESC, id DESC) INCLUDE (reference, provider_reference, network_reference, gateway_reference, idempotency_key, merchant_id);

--
-- Name: payment_attempts_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_status_created_at_idx ON public.payment_attempts USING btree (status, created_at);

--
-- Name: payment_attempts_succeeded_settled_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_succeeded_settled_at_idx ON public.payment_attempts USING btree (COALESCE(terminal_at, created_at)) INCLUDE (route_id, total_charged_amount) WHERE (status = 'SUCCEEDED'::public."AttemptStatus");

--
-- Name: payment_attempts_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_trgm_search_idx ON public.payment_attempts USING gin (reference public.gin_trgm_ops, provider_reference public.gin_trgm_ops, gateway_reference public.gin_trgm_ops, network_reference public.gin_trgm_ops) WITH (fastupdate='on', gin_pending_list_limit='16384');

--
-- Name: payment_attempts_wallet_gl_account_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_wallet_gl_account_id_idx ON public.payment_attempts USING btree (wallet_gl_account_id) WHERE (wallet_gl_account_id IS NOT NULL);

--
-- Name: payment_attempts_wallet_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_attempts_wallet_id_idx ON public.payment_attempts USING btree (wallet_id);

--
-- Name: payment_links_application_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_links_application_id_created_at_idx ON public.payment_links USING btree (application_id, created_at);

--
-- Name: payment_links_application_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_links_application_id_idx ON public.payment_links USING btree (application_id);

--
-- Name: payment_links_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX payment_links_key_key ON public.payment_links USING btree (key);

--
-- Name: payment_links_pending_expiry_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_links_pending_expiry_idx ON public.payment_links USING btree (expires_at) WHERE ((state = 'PENDING'::public."PaymentLinkState") AND (expires_at IS NOT NULL));

--
-- Name: payment_links_state_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_links_state_created_at_idx ON public.payment_links USING btree (state, created_at);

--
-- Name: payment_links_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_links_state_idx ON public.payment_links USING btree (state);

--
-- Name: payment_links_wallet_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_links_wallet_id_idx ON public.payment_links USING btree (wallet_id);

--
-- Name: platform_setting_secrets_key_scope_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX platform_setting_secrets_key_scope_idx ON public.platform_setting_secrets USING btree (key, scope);

--
-- Name: platform_setting_secrets_key_scope_version_field_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX platform_setting_secrets_key_scope_version_field_key ON public.platform_setting_secrets USING btree (key, scope, version, field);

--
-- Name: platform_settings_key_scope_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX platform_settings_key_scope_idx ON public.platform_settings USING btree (key, scope);

--
-- Name: platform_settings_key_scope_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX platform_settings_key_scope_version_key ON public.platform_settings USING btree (key, scope, version);

--
-- Name: platform_settings_scope_key_version_uidx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX platform_settings_scope_key_version_uidx ON public.platform_settings USING btree (key, scope_type, scope_id, version);

--
-- Name: poll_policies_route_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX poll_policies_route_id_key ON public.poll_policies USING btree (route_id);

--
-- Name: pos_screens_pos_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX pos_screens_pos_id_idx ON public.pos_screens USING btree (pos_id);

--
-- Name: pos_screens_screen_code_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX pos_screens_screen_code_key ON public.pos_screens USING btree (screen_code);

--
-- Name: pos_terminals_application_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX pos_terminals_application_id_idx ON public.pos_terminals USING btree (application_id);

--
-- Name: pos_terminals_application_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX pos_terminals_application_id_status_idx ON public.pos_terminals USING btree (application_id, status);

--
-- Name: rail_fields_rail_id_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX rail_fields_rail_id_key_key ON public.rail_fields USING btree (rail_id, key);

--
-- Name: rail_routes_credential_policy_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rail_routes_credential_policy_idx ON public.rail_routes USING btree (credential_policy);

--
-- Name: rail_routes_health_next_probe_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rail_routes_health_next_probe_at_idx ON public.rail_routes USING btree (health_next_probe_at);

--
-- Name: rail_routes_health_override_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rail_routes_health_override_state_idx ON public.rail_routes USING btree (health_override_state);

--
-- Name: rail_routes_rail_id_gateway_id_credential_policy_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX rail_routes_rail_id_gateway_id_credential_policy_key ON public.rail_routes USING btree (rail_id, gateway_id, credential_policy);

--
-- Name: rail_routes_status_health_state_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rail_routes_status_health_state_idx ON public.rail_routes USING btree (status, health_state);

--
-- Name: rails_blocked_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rails_blocked_idx ON public.rails USING btree (blocked);

--
-- Name: rails_code_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX rails_code_key ON public.rails USING btree (code);

--
-- Name: rails_collection_mode_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rails_collection_mode_idx ON public.rails USING btree (collection_mode);

--
-- Name: rails_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rails_trgm_search_idx ON public.rails USING gin (code public.gin_trgm_ops, name_en public.gin_trgm_ops, name_ar public.gin_trgm_ops);

--
-- Name: reconciliation_items_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_items_created_at_idx ON public.reconciliation_items USING btree (created_at);

--
-- Name: reconciliation_items_gateway_currency_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_items_gateway_currency_idx ON public.reconciliation_items USING btree (gateway_id, currency);

--
-- Name: reconciliation_items_result_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_items_result_idx ON public.reconciliation_items USING btree (result);

--
-- Name: reconciliation_items_run_currency_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_items_run_currency_idx ON public.reconciliation_items USING btree (run_id, currency);

--
-- Name: reconciliation_items_run_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_items_run_id_created_at_idx ON public.reconciliation_items USING btree (run_id, created_at);

--
-- Name: reconciliation_runs_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_created_at_idx ON public.reconciliation_runs USING btree (created_at);

--
-- Name: reconciliation_runs_currency_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_currency_idx ON public.reconciliation_runs USING btree (currency);

--
-- Name: reconciliation_runs_file_hash_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_file_hash_idx ON public.reconciliation_runs USING btree (file_hash);

--
-- Name: reconciliation_runs_ingested_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_ingested_at_idx ON public.reconciliation_runs USING btree (ingested_at);

--
-- Name: reconciliation_runs_statement_source_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_statement_source_id_created_at_idx ON public.reconciliation_runs USING btree (statement_source_id, created_at);

--
-- Name: reconciliation_runs_statement_source_id_file_hash_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX reconciliation_runs_statement_source_id_file_hash_key ON public.reconciliation_runs USING btree (statement_source_id, file_hash);

--
-- Name: reconciliation_runs_statement_source_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_statement_source_id_idx ON public.reconciliation_runs USING btree (statement_source_id);

--
-- Name: reconciliation_runs_trgm_file_name_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reconciliation_runs_trgm_file_name_idx ON public.reconciliation_runs USING gin (file_name public.gin_trgm_ops);

--
-- Name: redirect_definitions_route_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX redirect_definitions_route_id_key ON public.redirect_definitions USING btree (route_id);

--
-- Name: refresh_token_families_expiry_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX refresh_token_families_expiry_idx ON public.refresh_token_families USING btree (expires_at) WHERE (revoked = false);

--
-- Name: refresh_token_families_user_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX refresh_token_families_user_id_idx ON public.refresh_token_families USING btree (user_id, revoked);

--
-- Name: regulatory_report_outputs_current_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_report_outputs_current_key ON public.regulatory_report_outputs USING btree (report_id, format) WHERE (superseded_at IS NULL);

--
-- Name: regulatory_report_outputs_report_id_format_revision_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_report_outputs_report_id_format_revision_key ON public.regulatory_report_outputs USING btree (report_id, format, revision);

--
-- Name: regulatory_report_outputs_report_id_format_superseded_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_report_outputs_report_id_format_superseded_at_idx ON public.regulatory_report_outputs USING btree (report_id, format, superseded_at);

--
-- Name: regulatory_report_schemas_authority_report_type_format_status_i; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_report_schemas_authority_report_type_format_status_i ON public.regulatory_report_schemas USING btree (authority, report_type, format, status);

--
-- Name: regulatory_report_schemas_authority_schema_code_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_report_schemas_authority_schema_code_version_key ON public.regulatory_report_schemas USING btree (authority, schema_code, version);

--
-- Name: regulatory_report_schemas_schema_code_version_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_report_schemas_schema_code_version_idx ON public.regulatory_report_schemas USING btree (schema_code, version);

--
-- Name: regulatory_report_schemas_seed_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_report_schemas_seed_key_key ON public.regulatory_report_schemas USING btree (seed_key);

--
-- Name: regulatory_reports_aml_case_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_aml_case_id_idx ON public.regulatory_reports USING btree (aml_case_id);

--
-- Name: regulatory_reports_attempt_subject_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_attempt_subject_idx ON public.regulatory_reports USING btree (subject_id, created_at) WHERE (subject_type = 'PAYMENT_ATTEMPT'::text);

--
-- Name: regulatory_reports_code_period_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_reports_code_period_key ON public.regulatory_reports USING btree (report_code, period_key) WHERE ((report_code IS NOT NULL) AND (period_key IS NOT NULL));

--
-- Name: regulatory_reports_due_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_due_at_idx ON public.regulatory_reports USING btree (due_at);

--
-- Name: regulatory_reports_open_due_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_open_due_idx ON public.regulatory_reports USING btree (due_at) WHERE ((due_at IS NOT NULL) AND (status = ANY (ARRAY['DRAFT'::public."RegulatoryReportStatus", 'PENDING_CHECKER'::public."RegulatoryReportStatus", 'APPROVED'::public."RegulatoryReportStatus"])));

--
-- Name: regulatory_reports_report_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_report_type_idx ON public.regulatory_reports USING btree (report_type);

--
-- Name: regulatory_reports_status_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_status_created_at_idx ON public.regulatory_reports USING btree (status, created_at);

--
-- Name: regulatory_reports_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_status_idx ON public.regulatory_reports USING btree (status);

--
-- Name: regulatory_reports_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX regulatory_reports_trgm_search_idx ON public.regulatory_reports USING gin (subject_id public.gin_trgm_ops, submission_ref public.gin_trgm_ops, authority public.gin_trgm_ops);

--
-- Name: regulatory_rule_schema_bindings_rule_id_format_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_rule_schema_bindings_rule_id_format_key ON public.regulatory_rule_schema_bindings USING btree (rule_id, format);

--
-- Name: regulatory_schema_default_bindings_authority_report_type_report; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX regulatory_schema_default_bindings_authority_report_type_report ON public.regulatory_schema_default_bindings USING btree (authority, report_type, report_code, format);

--
-- Name: report_asset_bundles_bundle_sha256_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX report_asset_bundles_bundle_sha256_key ON public.report_asset_bundles USING btree (bundle_sha256);

--
-- Name: report_asset_bundles_uploader_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_asset_bundles_uploader_created_idx ON public.report_asset_bundles USING btree (uploaded_by_user_id, created_at DESC);

--
-- Name: report_chrome_specs_code_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX report_chrome_specs_code_version_key ON public.report_chrome_specs USING btree (code, version);

--
-- Name: report_chrome_specs_one_default_per_type_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX report_chrome_specs_one_default_per_type_idx ON public.report_chrome_specs USING btree (chrome_type) WHERE ((is_default_global = true) AND (status = 'PUBLISHED'::public."ReportSpecStatus"));

--
-- Name: report_chrome_specs_type_status_default_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_chrome_specs_type_status_default_idx ON public.report_chrome_specs USING btree (chrome_type, status, is_default_global);

--
-- Name: report_definition_specs_audience_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_definition_specs_audience_status_idx ON public.report_definition_specs USING btree (audience_scope, status);

--
-- Name: report_definition_specs_code_version_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX report_definition_specs_code_version_key ON public.report_definition_specs USING btree (code, version);

--
-- Name: report_definition_specs_one_latest_published_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX report_definition_specs_one_latest_published_idx ON public.report_definition_specs USING btree (code) WHERE (is_latest_published = true);

--
-- Name: report_definition_specs_published_cat_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_definition_specs_published_cat_idx ON public.report_definition_specs USING btree (status, is_latest_published, category);

--
-- Name: report_execution_audit_actor_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_execution_audit_actor_created_idx ON public.report_execution_audit USING btree (actor_user_id, created_at DESC);

--
-- Name: report_execution_audit_merchant_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_execution_audit_merchant_created_idx ON public.report_execution_audit USING btree (scoped_merchant_id, created_at DESC);

--
-- Name: report_execution_audit_spec_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX report_execution_audit_spec_created_idx ON public.report_execution_audit USING btree (report_spec_id, created_at DESC);

--
-- Name: reporting_rules_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX reporting_rules_status_idx ON public.reporting_rules USING btree (status);

--
-- Name: retention_runs_ran_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX retention_runs_ran_at_idx ON public.retention_runs USING btree (ran_at DESC);

--
-- Name: retention_runs_table_ran_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX retention_runs_table_ran_at_idx ON public.retention_runs USING btree (table_name, ran_at DESC);

--
-- Name: rm_merchant_daily_stats_day_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rm_merchant_daily_stats_day_idx ON public.rm_merchant_daily_stats USING btree (day);

--
-- Name: rm_route_daily_volumes_day_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rm_route_daily_volumes_day_idx ON public.rm_route_daily_volumes USING btree (day);

--
-- Name: route_health_events_route_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX route_health_events_route_id_created_at_idx ON public.route_health_events USING btree (route_id, created_at);

--
-- Name: route_health_probes_route_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX route_health_probes_route_id_created_at_idx ON public.route_health_probes USING btree (route_id, created_at);

--
-- Name: session_revocations_expires_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX session_revocations_expires_at_idx ON public.session_revocations USING btree (expires_at);

--
-- Name: statement_sources_currency_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX statement_sources_currency_idx ON public.statement_sources USING btree (currency);

--
-- Name: statement_sources_gateway_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX statement_sources_gateway_id_idx ON public.statement_sources USING btree (gateway_id);

--
-- Name: status_rules_gateway_version_id_phase_order_index_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX status_rules_gateway_version_id_phase_order_index_key ON public.status_rules USING btree (gateway_version_id, phase, order_index);

--
-- Name: step_outputs_step_id_name_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX step_outputs_step_id_name_key ON public.step_outputs USING btree (step_id, name);

--
-- Name: step_parameters_step_id_place_key_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX step_parameters_step_id_place_key_key ON public.step_parameters USING btree (step_id, place, key);

--
-- Name: user_access_roles_role_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX user_access_roles_role_id_idx ON public.user_access_roles USING btree (role_id);

--
-- Name: user_identities_kind_identifier_normalized_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX user_identities_kind_identifier_normalized_key ON public.user_identities USING btree (kind, identifier_normalized);

--
-- Name: user_identities_provider_subject_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX user_identities_provider_subject_key ON public.user_identities USING btree (provider_subject);

--
-- Name: user_identities_user_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX user_identities_user_id_idx ON public.user_identities USING btree (user_id);

--
-- Name: users_email_bidx_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX users_email_bidx_idx ON public.users USING btree (email_bidx) WHERE (email_bidx IS NOT NULL);

--
-- Name: users_email_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX users_email_key ON public.users USING btree (email);

--
-- Name: users_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX users_merchant_id_idx ON public.users USING btree (merchant_id);

--
-- Name: users_merchant_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX users_merchant_id_status_idx ON public.users USING btree (merchant_id, status);

--
-- Name: users_phone_bidx_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX users_phone_bidx_idx ON public.users USING btree (phone_bidx) WHERE (phone_bidx IS NOT NULL);

--
-- Name: users_role_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX users_role_idx ON public.users USING btree (role);

--
-- Name: users_trgm_search_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX users_trgm_search_idx ON public.users USING gin (email public.gin_trgm_ops, phone public.gin_trgm_ops);

--
-- Name: velocity_rules_active_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX velocity_rules_active_idx ON public.velocity_rules USING btree (active);

--
-- Name: velocity_rules_scope_type_scope_value_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX velocity_rules_scope_type_scope_value_idx ON public.velocity_rules USING btree (scope_type, scope_value);

--
-- Name: wallets_gl_account_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX wallets_gl_account_id_key ON public.wallets USING btree (gl_account_id);

--
-- Name: wallets_merchant_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX wallets_merchant_id_idx ON public.wallets USING btree (merchant_id);

--
-- Name: wallets_merchant_id_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX wallets_merchant_id_status_idx ON public.wallets USING btree (merchant_id, status);

--
-- Name: webhook_delivery_attempts_delivery_attempt_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX webhook_delivery_attempts_delivery_attempt_key ON public.webhook_delivery_attempts USING btree (delivery_id, attempt_no);

--
-- Name: webhook_delivery_attempts_delivery_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX webhook_delivery_attempts_delivery_idx ON public.webhook_delivery_attempts USING btree (delivery_id, attempt_no);

--
-- Name: widget_definitions_route_id_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX widget_definitions_route_id_key ON public.widget_definitions USING btree (route_id);

--
-- Name: audit_outbox_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.audit_outbox_v2_pkey ATTACH PARTITION public.audit_outbox_v2_default_pkey;

--
-- Name: background_jobs_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.background_jobs_v2_pkey ATTACH PARTITION public.background_jobs_v2_default_pkey;

--
-- Name: inbound_events_v2_default_gateway_code_dedupe_key_created_a_key; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.inbound_events_v2_dedupe_uidx ATTACH PARTITION public.inbound_events_v2_default_gateway_code_dedupe_key_created_a_key;

--
-- Name: inbound_events_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.inbound_events_v2_pkey ATTACH PARTITION public.inbound_events_v2_default_pkey;

--
-- Name: journal_lines_2023_01_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_01_created_at_idx;

--
-- Name: journal_lines_2023_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_01_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_01_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_01_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_01_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_01_pkey;

--
-- Name: journal_lines_2023_02_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_02_created_at_idx;

--
-- Name: journal_lines_2023_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_02_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_02_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_02_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_02_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_02_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_02_pkey;

--
-- Name: journal_lines_2023_03_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_03_created_at_idx;

--
-- Name: journal_lines_2023_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_03_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_03_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_03_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_03_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_03_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_03_pkey;

--
-- Name: journal_lines_2023_04_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_04_created_at_idx;

--
-- Name: journal_lines_2023_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_04_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_04_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_04_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_04_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_04_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_04_pkey;

--
-- Name: journal_lines_2023_05_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_05_created_at_idx;

--
-- Name: journal_lines_2023_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_05_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_05_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_05_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_05_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_05_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_05_pkey;

--
-- Name: journal_lines_2023_06_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_06_created_at_idx;

--
-- Name: journal_lines_2023_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_06_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_06_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_06_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_06_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_06_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_06_pkey;

--
-- Name: journal_lines_2023_07_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_07_created_at_idx;

--
-- Name: journal_lines_2023_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_07_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_07_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_07_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_07_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_07_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_07_pkey;

--
-- Name: journal_lines_2023_08_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_08_created_at_idx;

--
-- Name: journal_lines_2023_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_08_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_08_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_08_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_08_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_08_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_08_pkey;

--
-- Name: journal_lines_2023_09_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_09_created_at_idx;

--
-- Name: journal_lines_2023_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_09_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_09_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_09_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_09_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_09_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_09_pkey;

--
-- Name: journal_lines_2023_10_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_10_created_at_idx;

--
-- Name: journal_lines_2023_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_10_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_10_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_10_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_10_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_10_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_10_pkey;

--
-- Name: journal_lines_2023_11_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_11_created_at_idx;

--
-- Name: journal_lines_2023_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_11_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_11_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_11_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_11_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_11_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_11_pkey;

--
-- Name: journal_lines_2023_12_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2023_12_created_at_idx;

--
-- Name: journal_lines_2023_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2023_12_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2023_12_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2023_12_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2023_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2023_12_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2023_12_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2023_12_pkey;

--
-- Name: journal_lines_2024_01_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_01_created_at_idx;

--
-- Name: journal_lines_2024_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_01_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_01_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_01_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_01_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_01_pkey;

--
-- Name: journal_lines_2024_02_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_02_created_at_idx;

--
-- Name: journal_lines_2024_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_02_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_02_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_02_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_02_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_02_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_02_pkey;

--
-- Name: journal_lines_2024_03_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_03_created_at_idx;

--
-- Name: journal_lines_2024_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_03_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_03_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_03_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_03_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_03_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_03_pkey;

--
-- Name: journal_lines_2024_04_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_04_created_at_idx;

--
-- Name: journal_lines_2024_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_04_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_04_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_04_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_04_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_04_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_04_pkey;

--
-- Name: journal_lines_2024_05_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_05_created_at_idx;

--
-- Name: journal_lines_2024_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_05_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_05_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_05_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_05_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_05_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_05_pkey;

--
-- Name: journal_lines_2024_06_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_06_created_at_idx;

--
-- Name: journal_lines_2024_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_06_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_06_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_06_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_06_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_06_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_06_pkey;

--
-- Name: journal_lines_2024_07_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_07_created_at_idx;

--
-- Name: journal_lines_2024_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_07_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_07_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_07_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_07_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_07_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_07_pkey;

--
-- Name: journal_lines_2024_08_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_08_created_at_idx;

--
-- Name: journal_lines_2024_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_08_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_08_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_08_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_08_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_08_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_08_pkey;

--
-- Name: journal_lines_2024_09_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_09_created_at_idx;

--
-- Name: journal_lines_2024_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_09_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_09_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_09_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_09_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_09_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_09_pkey;

--
-- Name: journal_lines_2024_10_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_10_created_at_idx;

--
-- Name: journal_lines_2024_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_10_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_10_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_10_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_10_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_10_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_10_pkey;

--
-- Name: journal_lines_2024_11_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_11_created_at_idx;

--
-- Name: journal_lines_2024_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_11_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_11_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_11_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_11_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_11_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_11_pkey;

--
-- Name: journal_lines_2024_12_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2024_12_created_at_idx;

--
-- Name: journal_lines_2024_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2024_12_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2024_12_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2024_12_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2024_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2024_12_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2024_12_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2024_12_pkey;

--
-- Name: journal_lines_2025_01_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_01_created_at_idx;

--
-- Name: journal_lines_2025_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_01_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_01_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_01_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_01_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_01_pkey;

--
-- Name: journal_lines_2025_02_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_02_created_at_idx;

--
-- Name: journal_lines_2025_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_02_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_02_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_02_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_02_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_02_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_02_pkey;

--
-- Name: journal_lines_2025_03_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_03_created_at_idx;

--
-- Name: journal_lines_2025_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_03_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_03_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_03_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_03_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_03_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_03_pkey;

--
-- Name: journal_lines_2025_04_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_04_created_at_idx;

--
-- Name: journal_lines_2025_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_04_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_04_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_04_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_04_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_04_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_04_pkey;

--
-- Name: journal_lines_2025_05_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_05_created_at_idx;

--
-- Name: journal_lines_2025_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_05_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_05_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_05_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_05_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_05_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_05_pkey;

--
-- Name: journal_lines_2025_06_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_06_created_at_idx;

--
-- Name: journal_lines_2025_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_06_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_06_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_06_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_06_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_06_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_06_pkey;

--
-- Name: journal_lines_2025_07_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_07_created_at_idx;

--
-- Name: journal_lines_2025_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_07_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_07_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_07_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_07_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_07_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_07_pkey;

--
-- Name: journal_lines_2025_08_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_08_created_at_idx;

--
-- Name: journal_lines_2025_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_08_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_08_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_08_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_08_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_08_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_08_pkey;

--
-- Name: journal_lines_2025_09_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_09_created_at_idx;

--
-- Name: journal_lines_2025_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_09_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_09_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_09_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_09_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_09_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_09_pkey;

--
-- Name: journal_lines_2025_10_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_10_created_at_idx;

--
-- Name: journal_lines_2025_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_10_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_10_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_10_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_10_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_10_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_10_pkey;

--
-- Name: journal_lines_2025_11_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_11_created_at_idx;

--
-- Name: journal_lines_2025_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_11_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_11_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_11_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_11_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_11_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_11_pkey;

--
-- Name: journal_lines_2025_12_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2025_12_created_at_idx;

--
-- Name: journal_lines_2025_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2025_12_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2025_12_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2025_12_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2025_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2025_12_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2025_12_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2025_12_pkey;

--
-- Name: journal_lines_2026_01_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_01_created_at_idx;

--
-- Name: journal_lines_2026_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_01_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_01_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_01_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_01_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_01_pkey;

--
-- Name: journal_lines_2026_02_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_02_created_at_idx;

--
-- Name: journal_lines_2026_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_02_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_02_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_02_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_02_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_02_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_02_pkey;

--
-- Name: journal_lines_2026_03_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_03_created_at_idx;

--
-- Name: journal_lines_2026_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_03_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_03_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_03_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_03_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_03_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_03_pkey;

--
-- Name: journal_lines_2026_04_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_04_created_at_idx;

--
-- Name: journal_lines_2026_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_04_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_04_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_04_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_04_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_04_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_04_pkey;

--
-- Name: journal_lines_2026_05_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_05_created_at_idx;

--
-- Name: journal_lines_2026_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_05_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_05_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_05_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_05_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_05_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_05_pkey;

--
-- Name: journal_lines_2026_06_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_06_created_at_idx;

--
-- Name: journal_lines_2026_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_06_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_06_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_06_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_06_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_06_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_06_pkey;

--
-- Name: journal_lines_2026_07_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_07_created_at_idx;

--
-- Name: journal_lines_2026_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_07_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_07_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_07_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_07_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_07_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_07_pkey;

--
-- Name: journal_lines_2026_08_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_08_created_at_idx;

--
-- Name: journal_lines_2026_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_08_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_08_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_08_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_08_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_08_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_08_pkey;

--
-- Name: journal_lines_2026_09_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_09_created_at_idx;

--
-- Name: journal_lines_2026_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_09_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_09_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_09_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_09_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_09_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_09_pkey;

--
-- Name: journal_lines_2026_10_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_10_created_at_idx;

--
-- Name: journal_lines_2026_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_10_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_10_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_10_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_10_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_10_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_10_pkey;

--
-- Name: journal_lines_2026_11_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_11_created_at_idx;

--
-- Name: journal_lines_2026_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_11_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_11_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_11_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_11_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_11_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_11_pkey;

--
-- Name: journal_lines_2026_12_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2026_12_created_at_idx;

--
-- Name: journal_lines_2026_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2026_12_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2026_12_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2026_12_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2026_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2026_12_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2026_12_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2026_12_pkey;

--
-- Name: journal_lines_2027_01_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_01_created_at_idx;

--
-- Name: journal_lines_2027_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_01_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_01_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_01_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_01_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_01_pkey;

--
-- Name: journal_lines_2027_02_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_02_created_at_idx;

--
-- Name: journal_lines_2027_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_02_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_02_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_02_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_02_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_02_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_02_pkey;

--
-- Name: journal_lines_2027_03_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_03_created_at_idx;

--
-- Name: journal_lines_2027_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_03_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_03_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_03_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_03_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_03_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_03_pkey;

--
-- Name: journal_lines_2027_04_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_04_created_at_idx;

--
-- Name: journal_lines_2027_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_04_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_04_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_04_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_04_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_04_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_04_pkey;

--
-- Name: journal_lines_2027_05_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_05_created_at_idx;

--
-- Name: journal_lines_2027_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_05_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_05_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_05_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_05_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_05_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_05_pkey;

--
-- Name: journal_lines_2027_06_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_06_created_at_idx;

--
-- Name: journal_lines_2027_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_06_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_06_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_06_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_06_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_06_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_06_pkey;

--
-- Name: journal_lines_2027_07_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_07_created_at_idx;

--
-- Name: journal_lines_2027_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_07_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_07_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_07_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_07_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_07_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_07_pkey;

--
-- Name: journal_lines_2027_08_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_08_created_at_idx;

--
-- Name: journal_lines_2027_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_08_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_08_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_08_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_08_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_08_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_08_pkey;

--
-- Name: journal_lines_2027_09_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_09_created_at_idx;

--
-- Name: journal_lines_2027_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_09_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_09_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_09_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_09_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_09_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_09_pkey;

--
-- Name: journal_lines_2027_10_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_10_created_at_idx;

--
-- Name: journal_lines_2027_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_10_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_10_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_10_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_10_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_10_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_10_pkey;

--
-- Name: journal_lines_2027_11_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_11_created_at_idx;

--
-- Name: journal_lines_2027_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_11_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_11_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_11_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_11_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_11_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_11_pkey;

--
-- Name: journal_lines_2027_12_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2027_12_created_at_idx;

--
-- Name: journal_lines_2027_12_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2027_12_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2027_12_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2027_12_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2027_12_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2027_12_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2027_12_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2027_12_pkey;

--
-- Name: journal_lines_2028_01_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_01_created_at_idx;

--
-- Name: journal_lines_2028_01_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_01_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_01_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_01_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_01_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_01_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_01_pkey;

--
-- Name: journal_lines_2028_02_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_02_created_at_idx;

--
-- Name: journal_lines_2028_02_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_02_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_02_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_02_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_02_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_02_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_02_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_02_pkey;

--
-- Name: journal_lines_2028_03_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_03_created_at_idx;

--
-- Name: journal_lines_2028_03_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_03_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_03_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_03_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_03_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_03_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_03_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_03_pkey;

--
-- Name: journal_lines_2028_04_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_04_created_at_idx;

--
-- Name: journal_lines_2028_04_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_04_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_04_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_04_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_04_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_04_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_04_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_04_pkey;

--
-- Name: journal_lines_2028_05_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_05_created_at_idx;

--
-- Name: journal_lines_2028_05_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_05_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_05_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_05_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_05_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_05_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_05_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_05_pkey;

--
-- Name: journal_lines_2028_06_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_06_created_at_idx;

--
-- Name: journal_lines_2028_06_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_06_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_06_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_06_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_06_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_06_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_06_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_06_pkey;

--
-- Name: journal_lines_2028_07_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_07_created_at_idx;

--
-- Name: journal_lines_2028_07_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_07_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_07_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_07_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_07_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_07_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_07_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_07_pkey;

--
-- Name: journal_lines_2028_08_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_08_created_at_idx;

--
-- Name: journal_lines_2028_08_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_08_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_08_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_08_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_08_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_08_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_08_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_08_pkey;

--
-- Name: journal_lines_2028_09_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_09_created_at_idx;

--
-- Name: journal_lines_2028_09_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_09_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_09_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_09_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_09_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_09_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_09_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_09_pkey;

--
-- Name: journal_lines_2028_10_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_10_created_at_idx;

--
-- Name: journal_lines_2028_10_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_10_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_10_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_10_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_10_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_10_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_10_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_10_pkey;

--
-- Name: journal_lines_2028_11_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_2028_11_created_at_idx;

--
-- Name: journal_lines_2028_11_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_2028_11_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_2028_11_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_2028_11_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_2028_11_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_2028_11_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_2028_11_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_2028_11_pkey;

--
-- Name: journal_lines_default_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_created_brin_idx ATTACH PARTITION public.journal_lines_default_created_at_idx;

--
-- Name: journal_lines_default_entry_id_created_at_gl_account_id_dir_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_entry_id_created_at_idx ATTACH PARTITION public.journal_lines_default_entry_id_created_at_gl_account_id_dir_idx;

--
-- Name: journal_lines_default_gl_account_id_created_at_direction_am_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_account_id_cov_idx ATTACH PARTITION public.journal_lines_default_gl_account_id_created_at_direction_am_idx;

--
-- Name: journal_lines_default_gl_account_id_shard_id_shard_seq_dire_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_shard_seq_idx ATTACH PARTITION public.journal_lines_default_gl_account_id_shard_id_shard_seq_dire_idx;

--
-- Name: journal_lines_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_pkey ATTACH PARTITION public.journal_lines_default_pkey;

--
-- Name: journal_lines_v2_2026_12_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_v2_pkey ATTACH PARTITION public.journal_lines_v2_2026_12_pkey;

--
-- Name: journal_lines_v2_2027_01_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_v2_pkey ATTACH PARTITION public.journal_lines_v2_2027_01_pkey;

--
-- Name: journal_lines_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.journal_lines_v2_pkey ATTACH PARTITION public.journal_lines_v2_default_pkey;

--
-- Name: merchant_events_default_merchant_id_id_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.merchant_events_merchant_id_idx ATTACH PARTITION public.merchant_events_default_merchant_id_id_idx;

--
-- Name: merchant_events_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.merchant_events_pkey ATTACH PARTITION public.merchant_events_default_pkey;

--
-- Name: merchant_webhook_deliveries_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.merchant_webhook_deliveries_v2_pkey ATTACH PARTITION public.merchant_webhook_deliveries_v2_default_pkey;

--
-- Name: notifications_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.notifications_v2_pkey ATTACH PARTITION public.notifications_v2_default_pkey;

--
-- Name: outbox_events_v2_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.outbox_events_v2_pkey ATTACH PARTITION public.outbox_events_v2_default_pkey;

--
-- Name: payment_attempts_archive_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.payment_attempts_archive_pkey ATTACH PARTITION public.payment_attempts_archive_default_pkey;

--
-- Name: approval_requests approval_requests_checker_not_maker_update; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER approval_requests_checker_not_maker_update BEFORE UPDATE ON public.approval_requests FOR EACH ROW EXECUTE FUNCTION public.approval_requests_checker_not_maker();

--
-- Name: gl_accounts gl_accounts_create_shards; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER gl_accounts_create_shards AFTER INSERT ON public.gl_accounts FOR EACH ROW EXECUTE FUNCTION public.pgw_gl_account_create_shards();

--
-- Name: journal_lines journal_entry_balanced; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER journal_entry_balanced AFTER INSERT ON public.journal_lines DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.pgw_check_journal_entry_balanced();

--
-- Name: merchant_report_execution_audit merchant_report_execution_audit_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER merchant_report_execution_audit_append_only BEFORE DELETE OR UPDATE ON public.merchant_report_execution_audit FOR EACH ROW EXECUTE FUNCTION public.prevent_merchant_report_audit_mutation();

--
-- Name: merchant_report_execution_audit merchant_report_execution_audit_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER merchant_report_execution_audit_no_truncate BEFORE TRUNCATE ON public.merchant_report_execution_audit FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_merchant_report_audit_mutation();

--
-- Name: payment_attempts payment_attempts_health_markers; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER payment_attempts_health_markers BEFORE INSERT OR UPDATE ON public.payment_attempts FOR EACH ROW EXECUTE FUNCTION public.set_payment_attempt_health_markers();

--
-- Name: audit_chain_anchors pgw_audit_chain_anchors_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_audit_chain_anchors_no_truncate BEFORE TRUNCATE ON public.audit_chain_anchors FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_append_only_truncate();

--
-- Name: audit_log pgw_audit_log_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_audit_log_append_only BEFORE DELETE OR UPDATE ON public.audit_log FOR EACH ROW EXECUTE FUNCTION public.pgw_reject_audit_log_mutation();

--
-- Name: audit_log pgw_audit_log_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_audit_log_no_truncate BEFORE TRUNCATE ON public.audit_log FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: gl_shard_repairs pgw_gl_shard_repairs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_gl_shard_repairs_append_only BEFORE DELETE OR UPDATE ON public.gl_shard_repairs FOR EACH ROW EXECUTE FUNCTION public.pgw_append_only_mutation();

--
-- Name: gl_shard_repairs pgw_gl_shard_repairs_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_gl_shard_repairs_no_truncate BEFORE TRUNCATE ON public.gl_shard_repairs FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_append_only_truncate();

--
-- Name: journal_entries pgw_journal_entries_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_entries_append_only BEFORE DELETE OR UPDATE ON public.journal_entries FOR EACH ROW EXECUTE FUNCTION public.pgw_reject_ledger_mutation();

--
-- Name: journal_entries pgw_journal_entries_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_entries_no_truncate BEFORE TRUNCATE ON public.journal_entries FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines pgw_journal_lines_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_append_only BEFORE DELETE OR UPDATE ON public.journal_lines FOR EACH ROW EXECUTE FUNCTION public.pgw_reject_ledger_mutation();

--
-- Name: journal_lines pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_01 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_01 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_02 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_02 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_03 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_03 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_04 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_04 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_05 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_05 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_06 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_06 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_07 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_07 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_08 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_08 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_09 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_09 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_10 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_10 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_11 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_11 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2023_12 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2023_12 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_01 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_01 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_02 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_02 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_03 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_03 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_04 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_04 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_05 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_05 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_06 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_06 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_07 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_07 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_08 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_08 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_09 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_09 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_10 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_10 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_11 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_11 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2024_12 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2024_12 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_01 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_01 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_02 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_02 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_03 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_03 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_04 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_04 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_05 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_05 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_06 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_06 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_07 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_07 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_08 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_08 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_09 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_09 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_10 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_10 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_11 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_11 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2025_12 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2025_12 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_01 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_01 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_02 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_02 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_03 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_03 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_04 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_04 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_05 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_05 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_06 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_06 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_07 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_07 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_08 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_08 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_09 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_09 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_10 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_10 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_11 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_11 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2026_12 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2026_12 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_01 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_01 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_02 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_02 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_03 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_03 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_04 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_04 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_05 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_05 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_06 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_06 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_07 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_07 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_08 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_08 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_09 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_09 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_10 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_10 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_11 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_11 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2027_12 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2027_12 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_01 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_01 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_02 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_02 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_03 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_03 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_04 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_04 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_05 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_05 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_06 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_06 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_07 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_07 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_08 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_08 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_09 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_09 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_10 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_10 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_2028_11 pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_2028_11 FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: journal_lines_default pgw_journal_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_journal_lines_no_truncate BEFORE TRUNCATE ON public.journal_lines_default FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_reject_ledger_truncate();

--
-- Name: operator_case_events pgw_operator_case_events_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_operator_case_events_append_only BEFORE DELETE OR UPDATE ON public.operator_case_events FOR EACH ROW EXECUTE FUNCTION public.pgw_append_only_mutation();

--
-- Name: operator_case_events pgw_operator_case_events_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_operator_case_events_no_truncate BEFORE TRUNCATE ON public.operator_case_events FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_append_only_truncate();

--
-- Name: storage_object_access_logs pgw_storage_object_access_logs_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_storage_object_access_logs_no_truncate BEFORE TRUNCATE ON public.storage_object_access_logs FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_append_only_truncate();

--
-- Name: storage_objects pgw_storage_objects_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_storage_objects_no_truncate BEFORE TRUNCATE ON public.storage_objects FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_append_only_truncate();

--
-- Name: payment_attempts pgw_sync_attempt_tz; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_sync_attempt_tz BEFORE INSERT OR UPDATE ON public.payment_attempts FOR EACH ROW EXECUTE FUNCTION public.pgw_sync_attempt_tz();

--
-- Name: academy_certificates pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.academy_certificates FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: access_token_ips pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.access_token_ips FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: access_tokens pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.access_tokens FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: adjustments pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.adjustments FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: aml_cases pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.aml_cases FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: aml_policies pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.aml_policies FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: aml_rules pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.aml_rules FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: aml_screening_matches pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.aml_screening_matches FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: aml_screenings pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.aml_screenings FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: applications pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.applications FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: approval_policies pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.approval_policies FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: approval_requests pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.approval_requests FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: assets pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.assets FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: attempt_groups pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.attempt_groups FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: attempt_step_logs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.attempt_step_logs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: background_jobs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.background_jobs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: background_jobs_v2 pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.background_jobs_v2 FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: beneficial_owners pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.beneficial_owners FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: case_types pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.case_types FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: cashout_requests pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.cashout_requests FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: commission_profiles pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.commission_profiles FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: communication_channel_status pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.communication_channel_status FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: config_definitions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.config_definitions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: confirmation_channels pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.confirmation_channels FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: credential_sets pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.credential_sets FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: crypto_profiles pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.crypto_profiles FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: currencies pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.currencies FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: detail_change_logs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.detail_change_logs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: disputes pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.disputes FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: error_maps pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.error_maps FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: external_filing_adapters pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.external_filing_adapters FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: external_submissions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.external_submissions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: feature_flags pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.feature_flags FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: flow_steps pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.flow_steps FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: flows pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.flows FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_auth pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_auth FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_environments pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_environments FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_health_samples pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_health_samples FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_inquiry_schedules pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_inquiry_schedules FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_settings pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_settings FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_version_evidence pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_version_evidence FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateway_versions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateway_versions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gateways pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gateways FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gl_account_shards pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gl_account_shards FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: gl_accounts pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.gl_accounts FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: inbound_events pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.inbound_events FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: incident_action_items pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.incident_action_items FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: incidents pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.incidents FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: join_requests pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.join_requests FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: jurisdictions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.jurisdictions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: kyb_documents pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.kyb_documents FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: kyb_revalidation_requests pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.kyb_revalidation_requests FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: manual_instructions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.manual_instructions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: merchant_report_chrome_specs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.merchant_report_chrome_specs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: merchant_report_specs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.merchant_report_specs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: merchant_report_studio_status pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.merchant_report_studio_status FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: merchant_webhook_deliveries pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.merchant_webhook_deliveries FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: merchant_webhook_endpoints pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.merchant_webhook_endpoints FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: merchants pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.merchants FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: notification_templates pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.notification_templates FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: notifications pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.notifications FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: operator_cases pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.operator_cases FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: payment_attempt_details pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.payment_attempt_details FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: payment_attempts pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.payment_attempts FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: payment_links pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.payment_links FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: platform_setting_secrets pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.platform_setting_secrets FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: platform_settings pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.platform_settings FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: poll_policies pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.poll_policies FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: pos_screens pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.pos_screens FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: pos_terminals pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.pos_terminals FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: rail_fields pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.rail_fields FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: rail_routes pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.rail_routes FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: rails pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.rails FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: reconciliation_items pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.reconciliation_items FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: reconciliation_runs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.reconciliation_runs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: redirect_definitions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.redirect_definitions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: refresh_token_families pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.refresh_token_families FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: regulator_profiles pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.regulator_profiles FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: regulatory_report_outputs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.regulatory_report_outputs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: regulatory_report_schemas pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.regulatory_report_schemas FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: regulatory_reports pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.regulatory_reports FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: regulatory_schema_default_bindings pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.regulatory_schema_default_bindings FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: report_chrome_specs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.report_chrome_specs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: report_definition_specs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.report_definition_specs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: reporting_rules pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.reporting_rules FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: retry_policies pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.retry_policies FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: rm_ledger_daily_balances pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.rm_ledger_daily_balances FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: rm_merchant_daily_stats pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.rm_merchant_daily_stats FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: rm_route_daily_volumes pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.rm_route_daily_volumes FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: sla_policies pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.sla_policies FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: statement_sources pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.statement_sources FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: status_rules pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.status_rules FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: step_outputs pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.step_outputs FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: step_parameters pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.step_parameters FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: storage_objects pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.storage_objects FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: system_execution_plane pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.system_execution_plane FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: user_identities pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.user_identities FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: users pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.users FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: velocity_rules pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.velocity_rules FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: wallets pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.wallets FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: widget_definitions pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.widget_definitions FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: worker_controls pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.worker_controls FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: worker_cursors pgw_touch_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON public.worker_cursors FOR EACH ROW EXECUTE FUNCTION public.pgw_touch_updated_at();

--
-- Name: report_execution_audit report_execution_audit_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER report_execution_audit_no_truncate BEFORE TRUNCATE ON public.report_execution_audit FOR EACH STATEMENT EXECUTE FUNCTION public.pgw_report_execution_audit_append_only();

--
-- Name: report_execution_audit report_execution_audit_no_update_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER report_execution_audit_no_update_delete BEFORE DELETE OR UPDATE ON public.report_execution_audit FOR EACH ROW EXECUTE FUNCTION public.pgw_report_execution_audit_append_only();

--
-- Name: storage_object_access_logs storage_object_access_logs_append_only_trg; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER storage_object_access_logs_append_only_trg BEFORE DELETE OR UPDATE ON public.storage_object_access_logs FOR EACH ROW EXECUTE FUNCTION public.enforce_storage_access_log_append_only();

--
-- Name: storage_object_locks storage_object_locks_guard_trg; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER storage_object_locks_guard_trg BEFORE DELETE OR UPDATE ON public.storage_object_locks FOR EACH ROW EXECUTE FUNCTION public.enforce_storage_lock_invariants();

--
-- Name: storage_objects storage_objects_guard_trg; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER storage_objects_guard_trg BEFORE DELETE OR UPDATE ON public.storage_objects FOR EACH ROW EXECUTE FUNCTION public.enforce_storage_object_invariants();

--
-- Name: audit_chain_anchors trg_audit_chain_anchors_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_audit_chain_anchors_append_only BEFORE DELETE OR UPDATE ON public.audit_chain_anchors FOR EACH ROW EXECUTE FUNCTION public.audit_chain_anchors_append_only();

--
-- Name: access_tokens trg_fence_plane_access_tokens; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_fence_plane_access_tokens BEFORE INSERT OR UPDATE ON public.access_tokens FOR EACH ROW EXECUTE FUNCTION public.enforce_execution_plane_env_fence();

--
-- Name: payment_attempts trg_fence_plane_payment_attempts; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_fence_plane_payment_attempts BEFORE INSERT OR UPDATE ON public.payment_attempts FOR EACH ROW EXECUTE FUNCTION public.enforce_execution_plane_env_fence();

--
-- Name: payment_links trg_fence_plane_payment_links; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_fence_plane_payment_links BEFORE INSERT OR UPDATE ON public.payment_links FOR EACH ROW EXECUTE FUNCTION public.enforce_execution_plane_env_fence();

--
-- Name: system_execution_plane trg_guard_system_execution_plane; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_guard_system_execution_plane BEFORE INSERT OR DELETE OR UPDATE ON public.system_execution_plane FOR EACH ROW EXECUTE FUNCTION public.guard_system_execution_plane();

--
-- Name: confirmation_channels trg_provider_child_confirmation_channels; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_child_confirmation_channels BEFORE INSERT OR UPDATE ON public.confirmation_channels FOR EACH ROW EXECUTE FUNCTION public.enforce_provider_child_policy();

--
-- Name: credential_sets trg_provider_child_credential_sets; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_child_credential_sets BEFORE INSERT OR UPDATE ON public.credential_sets FOR EACH ROW EXECUTE FUNCTION public.enforce_provider_child_policy();

--
-- Name: gateway_auth trg_provider_child_gateway_auth; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_child_gateway_auth BEFORE INSERT OR UPDATE ON public.gateway_auth FOR EACH ROW EXECUTE FUNCTION public.enforce_provider_child_policy();

--
-- Name: gateway_environments trg_provider_child_gateway_environments; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_child_gateway_environments BEFORE INSERT OR UPDATE ON public.gateway_environments FOR EACH ROW EXECUTE FUNCTION public.enforce_provider_child_policy();

--
-- Name: rail_routes trg_provider_child_rail_routes; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_child_rail_routes BEFORE INSERT OR UPDATE ON public.rail_routes FOR EACH ROW EXECUTE FUNCTION public.enforce_provider_child_policy();

--
-- Name: gateway_wire_logs trg_provider_identity_gateway_wire_logs; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_identity_gateway_wire_logs BEFORE INSERT ON public.gateway_wire_logs FOR EACH ROW EXECUTE FUNCTION public.populate_wire_log_provider_identity();

--
-- Name: gateways trg_provider_identity_gateways; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_identity_gateways BEFORE INSERT OR UPDATE ON public.gateways FOR EACH ROW EXECUTE FUNCTION public.enforce_provider_identity_gateways();

--
-- Name: payment_attempts trg_provider_identity_payment_attempts; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_provider_identity_payment_attempts BEFORE INSERT OR UPDATE ON public.payment_attempts FOR EACH ROW EXECUTE FUNCTION public.populate_attempt_provider_identity();

--
-- Name: regulatory_report_schemas trg_regulatory_schema_definition_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_regulatory_schema_definition_guard BEFORE UPDATE ON public.regulatory_report_schemas FOR EACH ROW EXECUTE FUNCTION public.regulatory_schema_definition_guard();

--
-- Name: storage_object_access_logs trg_storage_access_logs_plane_fence; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_storage_access_logs_plane_fence BEFORE INSERT ON public.storage_object_access_logs FOR EACH ROW EXECUTE FUNCTION public.guard_storage_access_log_plane();

--
-- Name: storage_object_locks trg_storage_object_locks_plane_fence; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_storage_object_locks_plane_fence BEFORE INSERT OR UPDATE ON public.storage_object_locks FOR EACH ROW EXECUTE FUNCTION public.guard_storage_lock_plane();

--
-- Name: storage_objects trg_storage_objects_plane_fence; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_storage_objects_plane_fence BEFORE INSERT OR UPDATE ON public.storage_objects FOR EACH ROW EXECUTE FUNCTION public.guard_storage_object_plane();

--
-- Name: academy_certificates academy_certificates_revoked_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.academy_certificates
    ADD CONSTRAINT academy_certificates_revoked_by_user_id_fkey FOREIGN KEY (revoked_by_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: academy_certificates academy_certificates_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.academy_certificates
    ADD CONSTRAINT academy_certificates_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: access_role_authorities access_role_authorities_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_role_authorities
    ADD CONSTRAINT access_role_authorities_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.access_roles(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: access_token_ips access_token_ips_token_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_token_ips
    ADD CONSTRAINT access_token_ips_token_id_fkey FOREIGN KEY (token_id) REFERENCES public.access_tokens(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: access_tokens access_tokens_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_tokens
    ADD CONSTRAINT access_tokens_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.applications(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: access_tokens access_tokens_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_tokens
    ADD CONSTRAINT access_tokens_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: adjustments adjustments_dispute_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_dispute_id_fkey FOREIGN KEY (dispute_id) REFERENCES public.disputes(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: adjustments adjustments_finding_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_finding_id_fkey FOREIGN KEY (finding_id) REFERENCES public.financial_integrity_findings(id) ON UPDATE CASCADE ON DELETE SET NULL NOT VALID;

--
-- Name: adjustments adjustments_journal_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_journal_entry_id_fkey FOREIGN KEY (journal_entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: adjustments adjustments_original_journal_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_original_journal_entry_id_fkey FOREIGN KEY (original_journal_entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;

--
-- Name: adjustments adjustments_reverses_adjustment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_reverses_adjustment_id_fkey FOREIGN KEY (reverses_adjustment_id) REFERENCES public.adjustments(id) ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;

--
-- Name: adjustments adjustments_source_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_source_attempt_id_fkey FOREIGN KEY (source_attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: adjustments adjustments_source_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_source_gl_account_id_fkey FOREIGN KEY (source_gl_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;

--
-- Name: adjustments adjustments_target_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.adjustments
    ADD CONSTRAINT adjustments_target_gl_account_id_fkey FOREIGN KEY (target_gl_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: aml_case_evidence aml_case_evidence_aml_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_case_evidence
    ADD CONSTRAINT aml_case_evidence_aml_case_id_fkey FOREIGN KEY (aml_case_id) REFERENCES public.aml_cases(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: aml_case_evidence aml_case_evidence_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_case_evidence
    ADD CONSTRAINT aml_case_evidence_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: aml_cases aml_cases_assigned_reviewer_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_cases
    ADD CONSTRAINT aml_cases_assigned_reviewer_id_fkey FOREIGN KEY (assigned_reviewer_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: aml_cases aml_cases_hold_journal_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_cases
    ADD CONSTRAINT aml_cases_hold_journal_entry_id_fkey FOREIGN KEY (hold_journal_entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: aml_cases aml_cases_rule_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_cases
    ADD CONSTRAINT aml_cases_rule_id_fkey FOREIGN KEY (rule_id) REFERENCES public.aml_rules(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: aml_cases aml_cases_screening_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_cases
    ADD CONSTRAINT aml_cases_screening_id_fkey FOREIGN KEY (screening_id) REFERENCES public.aml_screenings(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: aml_rules aml_rules_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_rules
    ADD CONSTRAINT aml_rules_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: aml_screening_matches aml_screening_matches_disposition_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_screening_matches
    ADD CONSTRAINT aml_screening_matches_disposition_by_fkey FOREIGN KEY (disposition_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: aml_screening_matches aml_screening_matches_screening_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.aml_screening_matches
    ADD CONSTRAINT aml_screening_matches_screening_id_fkey FOREIGN KEY (screening_id) REFERENCES public.aml_screenings(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: applications applications_assigned_wallet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.applications
    ADD CONSTRAINT applications_assigned_wallet_id_fkey FOREIGN KEY (assigned_wallet_id) REFERENCES public.wallets(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: applications applications_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.applications
    ADD CONSTRAINT applications_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: approval_requests approval_requests_checker_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.approval_requests
    ADD CONSTRAINT approval_requests_checker_user_id_fkey FOREIGN KEY (checker_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: approval_requests approval_requests_maker_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.approval_requests
    ADD CONSTRAINT approval_requests_maker_user_id_fkey FOREIGN KEY (maker_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: assets assets_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.assets
    ADD CONSTRAINT assets_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: attempt_groups attempt_groups_link_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.attempt_groups
    ADD CONSTRAINT attempt_groups_link_id_fkey FOREIGN KEY (link_id) REFERENCES public.payment_links(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: attempt_step_logs attempt_step_logs_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.attempt_step_logs
    ADD CONSTRAINT attempt_step_logs_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: attempt_step_logs attempt_step_logs_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.attempt_step_logs
    ADD CONSTRAINT attempt_step_logs_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: attempt_step_logs attempt_step_logs_step_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.attempt_step_logs
    ADD CONSTRAINT attempt_step_logs_step_id_fkey FOREIGN KEY (step_id) REFERENCES public.flow_steps(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: audit_log audit_log_actor_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_log
    ADD CONSTRAINT audit_log_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: audit_log audit_log_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_log
    ADD CONSTRAINT audit_log_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: beneficial_owners beneficial_owners_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.beneficial_owners
    ADD CONSTRAINT beneficial_owners_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: business_calendar business_calendar_jurisdiction_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.business_calendar
    ADD CONSTRAINT business_calendar_jurisdiction_fkey FOREIGN KEY (jurisdiction) REFERENCES public.jurisdictions(code) ON DELETE CASCADE;

--
-- Name: cashout_requests cashout_requests_adjustment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cashout_requests
    ADD CONSTRAINT cashout_requests_adjustment_id_fkey FOREIGN KEY (adjustment_id) REFERENCES public.adjustments(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: cashout_requests cashout_requests_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cashout_requests
    ADD CONSTRAINT cashout_requests_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: cashout_requests cashout_requests_wallet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cashout_requests
    ADD CONSTRAINT cashout_requests_wallet_id_fkey FOREIGN KEY (wallet_id) REFERENCES public.wallets(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: commission_profiles commission_profiles_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.commission_profiles
    ADD CONSTRAINT commission_profiles_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.applications(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: commission_profiles commission_profiles_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.commission_profiles
    ADD CONSTRAINT commission_profiles_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: commission_profiles commission_profiles_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.commission_profiles
    ADD CONSTRAINT commission_profiles_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: confirmation_channels confirmation_channels_crypto_profile_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.confirmation_channels
    ADD CONSTRAINT confirmation_channels_crypto_profile_id_fkey FOREIGN KEY (crypto_profile_id) REFERENCES public.crypto_profiles(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: confirmation_channels confirmation_channels_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.confirmation_channels
    ADD CONSTRAINT confirmation_channels_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: confirmation_channels confirmation_channels_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.confirmation_channels
    ADD CONSTRAINT confirmation_channels_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: credential_sets credential_sets_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.credential_sets
    ADD CONSTRAINT credential_sets_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: credential_sets credential_sets_owner_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.credential_sets
    ADD CONSTRAINT credential_sets_owner_merchant_id_fkey FOREIGN KEY (owner_merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: crypto_profiles crypto_profiles_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.crypto_profiles
    ADD CONSTRAINT crypto_profiles_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: detail_change_logs detail_change_logs_actor_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.detail_change_logs
    ADD CONSTRAINT detail_change_logs_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: detail_change_logs detail_change_logs_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.detail_change_logs
    ADD CONSTRAINT detail_change_logs_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: detail_change_logs detail_change_logs_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.detail_change_logs
    ADD CONSTRAINT detail_change_logs_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: dispute_attachments dispute_attachments_dispute_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.dispute_attachments
    ADD CONSTRAINT dispute_attachments_dispute_id_fkey FOREIGN KEY (dispute_id) REFERENCES public.disputes(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: dispute_attachments dispute_attachments_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.dispute_attachments
    ADD CONSTRAINT dispute_attachments_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: dispute_attachments dispute_attachments_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.dispute_attachments
    ADD CONSTRAINT dispute_attachments_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: disputes disputes_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.disputes
    ADD CONSTRAINT disputes_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: disputes disputes_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.disputes
    ADD CONSTRAINT disputes_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: disputes disputes_rail_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.disputes
    ADD CONSTRAINT disputes_rail_id_fkey FOREIGN KEY (rail_id) REFERENCES public.rails(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: error_maps error_maps_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.error_maps
    ADD CONSTRAINT error_maps_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: external_submissions external_submissions_adapter_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_submissions
    ADD CONSTRAINT external_submissions_adapter_id_fkey FOREIGN KEY (adapter_id) REFERENCES public.external_filing_adapters(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: external_submissions external_submissions_report_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.external_submissions
    ADD CONSTRAINT external_submissions_report_id_fkey FOREIGN KEY (report_id) REFERENCES public.regulatory_reports(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: financial_integrity_audit_runs financial_integrity_audit_runs_triggered_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_audit_runs
    ADD CONSTRAINT financial_integrity_audit_runs_triggered_by_user_id_fkey FOREIGN KEY (triggered_by_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: financial_integrity_findings financial_integrity_findings_actual_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_actual_account_id_fkey FOREIGN KEY (actual_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: financial_integrity_findings financial_integrity_findings_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: financial_integrity_findings financial_integrity_findings_audit_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_audit_run_id_fkey FOREIGN KEY (audit_run_id) REFERENCES public.financial_integrity_audit_runs(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: financial_integrity_findings financial_integrity_findings_correction_journal_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_correction_journal_entry_id_fkey FOREIGN KEY (correction_journal_entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: financial_integrity_findings financial_integrity_findings_expected_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_expected_account_id_fkey FOREIGN KEY (expected_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: financial_integrity_findings financial_integrity_findings_journal_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.financial_integrity_findings
    ADD CONSTRAINT financial_integrity_findings_journal_entry_id_fkey FOREIGN KEY (journal_entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: flow_steps flow_steps_flow_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.flow_steps
    ADD CONSTRAINT flow_steps_flow_id_fkey FOREIGN KEY (flow_id) REFERENCES public.flows(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: flows flows_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.flows
    ADD CONSTRAINT flows_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: flows flows_rail_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.flows
    ADD CONSTRAINT flows_rail_id_fkey FOREIGN KEY (rail_id) REFERENCES public.rails(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: gateway_auth gateway_auth_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_auth
    ADD CONSTRAINT gateway_auth_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_environments gateway_environments_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_environments
    ADD CONSTRAINT gateway_environments_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_health_events gateway_health_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_health_events
    ADD CONSTRAINT gateway_health_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_health_events gateway_health_events_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_health_events
    ADD CONSTRAINT gateway_health_events_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_health_events gateway_health_events_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_health_events
    ADD CONSTRAINT gateway_health_events_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_health_samples gateway_health_samples_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_health_samples
    ADD CONSTRAINT gateway_health_samples_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_inquiry_schedules gateway_inquiry_schedules_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_inquiry_schedules
    ADD CONSTRAINT gateway_inquiry_schedules_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_inquiry_schedules gateway_inquiry_schedules_cancelled_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_inquiry_schedules
    ADD CONSTRAINT gateway_inquiry_schedules_cancelled_by_user_id_fkey FOREIGN KEY (cancelled_by_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_inquiry_schedules gateway_inquiry_schedules_operator_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_inquiry_schedules
    ADD CONSTRAINT gateway_inquiry_schedules_operator_case_id_fkey FOREIGN KEY (operator_case_id) REFERENCES public.operator_cases(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_inquiry_schedules gateway_inquiry_schedules_scheduled_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_inquiry_schedules
    ADD CONSTRAINT gateway_inquiry_schedules_scheduled_by_user_id_fkey FOREIGN KEY (scheduled_by_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_settings gateway_settings_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_settings
    ADD CONSTRAINT gateway_settings_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_status_events gateway_status_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_status_events
    ADD CONSTRAINT gateway_status_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_status_events gateway_status_events_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_status_events
    ADD CONSTRAINT gateway_status_events_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_status_events gateway_status_events_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_status_events
    ADD CONSTRAINT gateway_status_events_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_version_evidence gateway_version_evidence_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_version_evidence
    ADD CONSTRAINT gateway_version_evidence_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_versions gateway_versions_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_versions
    ADD CONSTRAINT gateway_versions_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateway_versions gateway_versions_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_versions
    ADD CONSTRAINT gateway_versions_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: gateway_versions gateway_versions_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_versions
    ADD CONSTRAINT gateway_versions_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: gateway_versions gateway_versions_rollback_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateway_versions
    ADD CONSTRAINT gateway_versions_rollback_version_id_fkey FOREIGN KEY (rollback_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateways gateways_active_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateways
    ADD CONSTRAINT gateways_active_version_id_fkey FOREIGN KEY (active_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateways gateways_health_override_approval_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateways
    ADD CONSTRAINT gateways_health_override_approval_id_fkey FOREIGN KEY (health_override_approval_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gateways gateways_health_override_set_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gateways
    ADD CONSTRAINT gateways_health_override_set_by_fkey FOREIGN KEY (health_override_set_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: gl_account_shards gl_account_shards_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_account_shards
    ADD CONSTRAINT gl_account_shards_gl_account_id_fkey FOREIGN KEY (gl_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: gl_accounts gl_accounts_credential_set_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_accounts
    ADD CONSTRAINT gl_accounts_credential_set_id_fkey FOREIGN KEY (credential_set_id) REFERENCES public.credential_sets(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: gl_accounts gl_accounts_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_accounts
    ADD CONSTRAINT gl_accounts_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: gl_shard_checkpoints gl_shard_checkpoints_shard_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_shard_checkpoints
    ADD CONSTRAINT gl_shard_checkpoints_shard_fkey FOREIGN KEY (gl_account_id, shard_id) REFERENCES public.gl_account_shards(gl_account_id, shard_id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: gl_shard_repairs gl_shard_repairs_shard_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.gl_shard_repairs
    ADD CONSTRAINT gl_shard_repairs_shard_fkey FOREIGN KEY (gl_account_id, shard_id) REFERENCES public.gl_account_shards(gl_account_id, shard_id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: inbound_events inbound_events_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events
    ADD CONSTRAINT inbound_events_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: inbound_events inbound_events_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events
    ADD CONSTRAINT inbound_events_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.confirmation_channels(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: inbound_events inbound_events_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.inbound_events
    ADD CONSTRAINT inbound_events_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: incident_action_items incident_action_items_incident_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_action_items
    ADD CONSTRAINT incident_action_items_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: incident_communications incident_communications_incident_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_communications
    ADD CONSTRAINT incident_communications_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: incident_links incident_links_incident_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_links
    ADD CONSTRAINT incident_links_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: incident_responders incident_responders_incident_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_responders
    ADD CONSTRAINT incident_responders_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: incident_timeline_entries incident_timeline_entries_incident_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.incident_timeline_entries
    ADD CONSTRAINT incident_timeline_entries_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: join_requests join_requests_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: join_requests join_requests_assigned_reviewer_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_assigned_reviewer_id_fkey FOREIGN KEY (assigned_reviewer_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: join_requests join_requests_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: join_requests join_requests_resubmission_of_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_resubmission_of_id_fkey FOREIGN KEY (resubmission_of_id) REFERENCES public.join_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: join_requests join_requests_screening_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_screening_id_fkey FOREIGN KEY (screening_id) REFERENCES public.aml_screenings(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: join_requests join_requests_submitted_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.join_requests
    ADD CONSTRAINT join_requests_submitted_by_user_id_fkey FOREIGN KEY (submitted_by_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: journal_lines journal_lines_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.journal_lines
    ADD CONSTRAINT journal_lines_entry_id_fkey FOREIGN KEY (entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: journal_lines journal_lines_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.journal_lines
    ADD CONSTRAINT journal_lines_gl_account_id_fkey FOREIGN KEY (gl_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: journal_lines_v2 journal_lines_v2_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.journal_lines_v2
    ADD CONSTRAINT journal_lines_v2_entry_id_fkey FOREIGN KEY (entry_id) REFERENCES public.journal_entries(id);

--
-- Name: journal_lines_v2 journal_lines_v2_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.journal_lines_v2
    ADD CONSTRAINT journal_lines_v2_gl_account_id_fkey FOREIGN KEY (gl_account_id) REFERENCES public.gl_accounts(id);

--
-- Name: jurisdictions jurisdictions_base_currency_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jurisdictions
    ADD CONSTRAINT jurisdictions_base_currency_fkey FOREIGN KEY (base_currency) REFERENCES public.currencies(code);

--
-- Name: kyb_documents kyb_documents_join_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_documents
    ADD CONSTRAINT kyb_documents_join_request_id_fkey FOREIGN KEY (join_request_id) REFERENCES public.join_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: kyb_documents kyb_documents_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_documents
    ADD CONSTRAINT kyb_documents_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: kyb_documents kyb_documents_reviewed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_documents
    ADD CONSTRAINT kyb_documents_reviewed_by_fkey FOREIGN KEY (reviewed_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: kyb_documents kyb_documents_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_documents
    ADD CONSTRAINT kyb_documents_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: kyb_documents kyb_documents_uploaded_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_documents
    ADD CONSTRAINT kyb_documents_uploaded_by_fkey FOREIGN KEY (uploaded_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: kyb_revalidation_requests kyb_revalidation_requests_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_revalidation_requests
    ADD CONSTRAINT kyb_revalidation_requests_document_id_fkey FOREIGN KEY (document_id) REFERENCES public.kyb_documents(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: kyb_revalidation_requests kyb_revalidation_requests_fulfilled_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_revalidation_requests
    ADD CONSTRAINT kyb_revalidation_requests_fulfilled_document_id_fkey FOREIGN KEY (fulfilled_document_id) REFERENCES public.kyb_documents(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: kyb_revalidation_requests kyb_revalidation_requests_join_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_revalidation_requests
    ADD CONSTRAINT kyb_revalidation_requests_join_request_id_fkey FOREIGN KEY (join_request_id) REFERENCES public.join_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: kyb_revalidation_requests kyb_revalidation_requests_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_revalidation_requests
    ADD CONSTRAINT kyb_revalidation_requests_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: kyb_revalidation_requests kyb_revalidation_requests_requested_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kyb_revalidation_requests
    ADD CONSTRAINT kyb_revalidation_requests_requested_by_fkey FOREIGN KEY (requested_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: ledger_archive_manifests ledger_archive_manifests_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ledger_archive_manifests
    ADD CONSTRAINT ledger_archive_manifests_gl_account_id_fkey FOREIGN KEY (gl_account_id) REFERENCES public.gl_accounts(id);

--
-- Name: manual_instructions manual_instructions_rail_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.manual_instructions
    ADD CONSTRAINT manual_instructions_rail_id_fkey FOREIGN KEY (rail_id) REFERENCES public.rails(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: merchant_report_asset_bundles merchant_report_asset_bundles_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_asset_bundles
    ADD CONSTRAINT merchant_report_asset_bundles_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_asset_bundles merchant_report_asset_bundles_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_asset_bundles
    ADD CONSTRAINT merchant_report_asset_bundles_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_chrome_specs merchant_report_chrome_specs_asset_bundle_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_chrome_specs
    ADD CONSTRAINT merchant_report_chrome_specs_asset_bundle_id_fkey FOREIGN KEY (asset_bundle_id) REFERENCES public.merchant_report_asset_bundles(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: merchant_report_chrome_specs merchant_report_chrome_specs_asset_bundle_tenant_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_chrome_specs
    ADD CONSTRAINT merchant_report_chrome_specs_asset_bundle_tenant_fkey FOREIGN KEY (asset_bundle_id, merchant_id) REFERENCES public.merchant_report_asset_bundles(id, merchant_id) ON UPDATE CASCADE ON DELETE SET NULL (asset_bundle_id);

--
-- Name: merchant_report_chrome_specs merchant_report_chrome_specs_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_chrome_specs
    ADD CONSTRAINT merchant_report_chrome_specs_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_execution_audit merchant_report_execution_audit_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_execution_audit
    ADD CONSTRAINT merchant_report_execution_audit_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_execution_audit merchant_report_execution_audit_merchant_spec_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_execution_audit
    ADD CONSTRAINT merchant_report_execution_audit_merchant_spec_id_fkey FOREIGN KEY (merchant_spec_id) REFERENCES public.merchant_report_specs(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_execution_audit merchant_report_execution_audit_spec_tenant_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_execution_audit
    ADD CONSTRAINT merchant_report_execution_audit_spec_tenant_fkey FOREIGN KEY (merchant_spec_id, merchant_id) REFERENCES public.merchant_report_specs(id, merchant_id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_rate_events merchant_report_rate_events_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_rate_events
    ADD CONSTRAINT merchant_report_rate_events_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_specs merchant_report_specs_asset_bundle_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_specs
    ADD CONSTRAINT merchant_report_specs_asset_bundle_id_fkey FOREIGN KEY (asset_bundle_id) REFERENCES public.merchant_report_asset_bundles(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: merchant_report_specs merchant_report_specs_asset_bundle_tenant_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_specs
    ADD CONSTRAINT merchant_report_specs_asset_bundle_tenant_fkey FOREIGN KEY (asset_bundle_id, merchant_id) REFERENCES public.merchant_report_asset_bundles(id, merchant_id) ON UPDATE CASCADE ON DELETE SET NULL (asset_bundle_id);

--
-- Name: merchant_report_specs merchant_report_specs_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_specs
    ADD CONSTRAINT merchant_report_specs_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_report_studio_status merchant_report_studio_status_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_report_studio_status
    ADD CONSTRAINT merchant_report_studio_status_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_webhook_deliveries merchant_webhook_deliveries_endpoint_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_deliveries
    ADD CONSTRAINT merchant_webhook_deliveries_endpoint_id_fkey FOREIGN KEY (endpoint_id) REFERENCES public.merchant_webhook_endpoints(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: merchant_webhook_deliveries merchant_webhook_deliveries_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_deliveries
    ADD CONSTRAINT merchant_webhook_deliveries_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_webhook_endpoints merchant_webhook_endpoints_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_endpoints
    ADD CONSTRAINT merchant_webhook_endpoints_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.applications(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: merchant_webhook_endpoints merchant_webhook_endpoints_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.merchant_webhook_endpoints
    ADD CONSTRAINT merchant_webhook_endpoints_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: mfa_challenges mfa_challenges_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.mfa_challenges
    ADD CONSTRAINT mfa_challenges_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: notifications notifications_recipient_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notifications
    ADD CONSTRAINT notifications_recipient_merchant_id_fkey FOREIGN KEY (recipient_merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: notifications notifications_recipient_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notifications
    ADD CONSTRAINT notifications_recipient_user_id_fkey FOREIGN KEY (recipient_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: oauth_login_tickets oauth_login_tickets_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oauth_login_tickets
    ADD CONSTRAINT oauth_login_tickets_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: operator_case_events operator_case_events_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_case_events
    ADD CONSTRAINT operator_case_events_case_id_fkey FOREIGN KEY (case_id) REFERENCES public.operator_cases(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: operator_case_links operator_case_links_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_case_links
    ADD CONSTRAINT operator_case_links_case_id_fkey FOREIGN KEY (case_id) REFERENCES public.operator_cases(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: operator_cases operator_cases_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases
    ADD CONSTRAINT operator_cases_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: operator_cases operator_cases_assignee_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases
    ADD CONSTRAINT operator_cases_assignee_user_id_fkey FOREIGN KEY (assignee_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: operator_cases operator_cases_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases
    ADD CONSTRAINT operator_cases_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: operator_cases operator_cases_reconciliation_item_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases
    ADD CONSTRAINT operator_cases_reconciliation_item_id_fkey FOREIGN KEY (reconciliation_item_id) REFERENCES public.reconciliation_items(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: operator_cases operator_cases_resolved_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.operator_cases
    ADD CONSTRAINT operator_cases_resolved_by_user_id_fkey FOREIGN KEY (resolved_by_user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: payment_attempt_details payment_attempt_details_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempt_details
    ADD CONSTRAINT payment_attempt_details_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON DELETE CASCADE;

--
-- Name: payment_attempts payment_attempts_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.applications(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_attempt_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_attempt_group_id_fkey FOREIGN KEY (attempt_group_id) REFERENCES public.attempt_groups(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_commission_profile_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_commission_profile_id_fkey FOREIGN KEY (commission_profile_id) REFERENCES public.commission_profiles(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_credential_set_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_credential_set_id_fkey FOREIGN KEY (credential_set_id) REFERENCES public.credential_sets(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_currency_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_currency_fkey FOREIGN KEY (currency) REFERENCES public.currencies(code) NOT VALID;

--
-- Name: payment_attempts payment_attempts_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_ledger_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_ledger_entry_id_fkey FOREIGN KEY (ledger_entry_id) REFERENCES public.journal_entries(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: payment_attempts payment_attempts_link_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_link_id_fkey FOREIGN KEY (link_id) REFERENCES public.payment_links(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_rail_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_rail_id_fkey FOREIGN KEY (rail_id) REFERENCES public.rails(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_attempts payment_attempts_wallet_binding_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_attempts
    ADD CONSTRAINT payment_attempts_wallet_binding_fkey FOREIGN KEY (wallet_id, wallet_gl_account_id) REFERENCES public.wallets(id, gl_account_id) ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;

--
-- Name: payment_links payment_links_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_links
    ADD CONSTRAINT payment_links_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.applications(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: payment_links payment_links_wallet_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_links
    ADD CONSTRAINT payment_links_wallet_id_fkey FOREIGN KEY (wallet_id) REFERENCES public.wallets(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: platform_setting_secrets platform_setting_secrets_setting_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.platform_setting_secrets
    ADD CONSTRAINT platform_setting_secrets_setting_fkey FOREIGN KEY (key, scope, version) REFERENCES public.platform_settings(key, scope, version) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: platform_settings platform_settings_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.platform_settings
    ADD CONSTRAINT platform_settings_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: poll_policies poll_policies_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.poll_policies
    ADD CONSTRAINT poll_policies_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: pos_screens pos_screens_pos_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pos_screens
    ADD CONSTRAINT pos_screens_pos_id_fkey FOREIGN KEY (pos_id) REFERENCES public.pos_terminals(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: pos_terminals pos_terminals_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pos_terminals
    ADD CONSTRAINT pos_terminals_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.applications(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: rail_fields rail_fields_rail_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rail_fields
    ADD CONSTRAINT rail_fields_rail_id_fkey FOREIGN KEY (rail_id) REFERENCES public.rails(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: rail_routes rail_routes_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rail_routes
    ADD CONSTRAINT rail_routes_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: rail_routes rail_routes_rail_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rail_routes
    ADD CONSTRAINT rail_routes_rail_id_fkey FOREIGN KEY (rail_id) REFERENCES public.rails(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: rails rails_logo_asset_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rails
    ADD CONSTRAINT rails_logo_asset_id_fkey FOREIGN KEY (logo_asset_id) REFERENCES public.assets(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: reconciliation_items reconciliation_items_attempt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reconciliation_items
    ADD CONSTRAINT reconciliation_items_attempt_id_fkey FOREIGN KEY (attempt_id) REFERENCES public.payment_attempts(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: reconciliation_items reconciliation_items_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reconciliation_items
    ADD CONSTRAINT reconciliation_items_run_id_fkey FOREIGN KEY (run_id) REFERENCES public.reconciliation_runs(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: reconciliation_runs reconciliation_runs_statement_source_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reconciliation_runs
    ADD CONSTRAINT reconciliation_runs_statement_source_id_fkey FOREIGN KEY (statement_source_id) REFERENCES public.statement_sources(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: reconciliation_runs reconciliation_runs_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reconciliation_runs
    ADD CONSTRAINT reconciliation_runs_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: redirect_definitions redirect_definitions_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.redirect_definitions
    ADD CONSTRAINT redirect_definitions_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: refresh_token_families refresh_token_families_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_token_families
    ADD CONSTRAINT refresh_token_families_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;

--
-- Name: regulatory_report_outputs regulatory_report_outputs_report_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_outputs
    ADD CONSTRAINT regulatory_report_outputs_report_id_fkey FOREIGN KEY (report_id) REFERENCES public.regulatory_reports(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: regulatory_report_outputs regulatory_report_outputs_schema_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_outputs
    ADD CONSTRAINT regulatory_report_outputs_schema_id_fkey FOREIGN KEY (schema_id) REFERENCES public.regulatory_report_schemas(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: regulatory_report_outputs regulatory_report_outputs_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_outputs
    ADD CONSTRAINT regulatory_report_outputs_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: regulatory_report_schemas regulatory_report_schemas_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_schemas
    ADD CONSTRAINT regulatory_report_schemas_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: regulatory_report_schemas regulatory_report_schemas_template_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_report_schemas
    ADD CONSTRAINT regulatory_report_schemas_template_object_id_fkey FOREIGN KEY (template_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: regulatory_reports regulatory_reports_aml_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_reports
    ADD CONSTRAINT regulatory_reports_aml_case_id_fkey FOREIGN KEY (aml_case_id) REFERENCES public.aml_cases(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: regulatory_reports regulatory_reports_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_reports
    ADD CONSTRAINT regulatory_reports_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: regulatory_rule_schema_bindings regulatory_rule_schema_bindings_rule_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_rule_schema_bindings
    ADD CONSTRAINT regulatory_rule_schema_bindings_rule_id_fkey FOREIGN KEY (rule_id) REFERENCES public.reporting_rules(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: regulatory_rule_schema_bindings regulatory_rule_schema_bindings_schema_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_rule_schema_bindings
    ADD CONSTRAINT regulatory_rule_schema_bindings_schema_id_fkey FOREIGN KEY (schema_id) REFERENCES public.regulatory_report_schemas(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: regulatory_schema_default_bindings regulatory_schema_default_bindings_schema_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.regulatory_schema_default_bindings
    ADD CONSTRAINT regulatory_schema_default_bindings_schema_id_fkey FOREIGN KEY (schema_id) REFERENCES public.regulatory_report_schemas(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: report_asset_bundle_entries report_asset_bundle_entries_bundle_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_asset_bundle_entries
    ADD CONSTRAINT report_asset_bundle_entries_bundle_id_fkey FOREIGN KEY (bundle_id) REFERENCES public.report_asset_bundles(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: report_asset_bundle_entries report_asset_bundle_entries_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_asset_bundle_entries
    ADD CONSTRAINT report_asset_bundle_entries_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: report_asset_bundles report_asset_bundles_storage_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_asset_bundles
    ADD CONSTRAINT report_asset_bundles_storage_object_id_fkey FOREIGN KEY (storage_object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: report_chrome_specs report_chrome_specs_asset_bundle_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_chrome_specs
    ADD CONSTRAINT report_chrome_specs_asset_bundle_id_fkey FOREIGN KEY (asset_bundle_id) REFERENCES public.report_asset_bundles(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: report_definition_specs report_definition_specs_asset_bundle_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_definition_specs
    ADD CONSTRAINT report_definition_specs_asset_bundle_id_fkey FOREIGN KEY (asset_bundle_id) REFERENCES public.report_asset_bundles(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: report_execution_audit report_execution_audit_report_spec_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.report_execution_audit
    ADD CONSTRAINT report_execution_audit_report_spec_id_fkey FOREIGN KEY (report_spec_id) REFERENCES public.report_definition_specs(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: reporting_rules reporting_rules_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reporting_rules
    ADD CONSTRAINT reporting_rules_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: rm_ledger_daily_balances rm_ledger_daily_balances_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rm_ledger_daily_balances
    ADD CONSTRAINT rm_ledger_daily_balances_gl_account_id_fkey FOREIGN KEY (gl_account_id) REFERENCES public.gl_accounts(id) ON DELETE CASCADE;

--
-- Name: route_health_events route_health_events_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.route_health_events
    ADD CONSTRAINT route_health_events_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: route_health_probes route_health_probes_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.route_health_probes
    ADD CONSTRAINT route_health_probes_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: statement_sources statement_sources_gateway_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.statement_sources
    ADD CONSTRAINT statement_sources_gateway_id_fkey FOREIGN KEY (gateway_id) REFERENCES public.gateways(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: status_rules status_rules_gateway_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.status_rules
    ADD CONSTRAINT status_rules_gateway_version_id_fkey FOREIGN KEY (gateway_version_id) REFERENCES public.gateway_versions(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: step_outputs step_outputs_step_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.step_outputs
    ADD CONSTRAINT step_outputs_step_id_fkey FOREIGN KEY (step_id) REFERENCES public.flow_steps(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: step_parameters step_parameters_crypto_profile_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.step_parameters
    ADD CONSTRAINT step_parameters_crypto_profile_id_fkey FOREIGN KEY (crypto_profile_id) REFERENCES public.crypto_profiles(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: step_parameters step_parameters_step_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.step_parameters
    ADD CONSTRAINT step_parameters_step_id_fkey FOREIGN KEY (step_id) REFERENCES public.flow_steps(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: storage_object_access_logs storage_object_access_logs_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_object_access_logs
    ADD CONSTRAINT storage_object_access_logs_object_id_fkey FOREIGN KEY (object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: storage_object_locks storage_object_locks_object_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.storage_object_locks
    ADD CONSTRAINT storage_object_locks_object_id_fkey FOREIGN KEY (object_id) REFERENCES public.storage_objects(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: user_access_roles user_access_roles_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_access_roles
    ADD CONSTRAINT user_access_roles_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.access_roles(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: user_access_roles user_access_roles_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_access_roles
    ADD CONSTRAINT user_access_roles_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: user_identities user_identities_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT user_identities_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: users users_invited_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_invited_by_fkey FOREIGN KEY (invited_by) REFERENCES public.users(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: users users_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: velocity_rules velocity_rules_approval_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.velocity_rules
    ADD CONSTRAINT velocity_rules_approval_request_id_fkey FOREIGN KEY (approval_request_id) REFERENCES public.approval_requests(id) ON UPDATE CASCADE ON DELETE SET NULL;

--
-- Name: wallets wallets_gl_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wallets
    ADD CONSTRAINT wallets_gl_account_id_fkey FOREIGN KEY (gl_account_id) REFERENCES public.gl_accounts(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: wallets wallets_merchant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wallets
    ADD CONSTRAINT wallets_merchant_id_fkey FOREIGN KEY (merchant_id) REFERENCES public.merchants(id) ON UPDATE CASCADE ON DELETE RESTRICT;

--
-- Name: widget_definitions widget_definitions_route_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.widget_definitions
    ADD CONSTRAINT widget_definitions_route_id_fkey FOREIGN KEY (route_id) REFERENCES public.rail_routes(id) ON UPDATE CASCADE ON DELETE CASCADE;

--
-- Name: access_tokens; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.access_tokens ENABLE ROW LEVEL SECURITY;

--
-- Name: adjustments; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.adjustments ENABLE ROW LEVEL SECURITY;

--
-- Name: applications; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.applications ENABLE ROW LEVEL SECURITY;

--
-- Name: cashout_requests; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.cashout_requests ENABLE ROW LEVEL SECURITY;

--
-- Name: disputes; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.disputes ENABLE ROW LEVEL SECURITY;

--
-- Name: merchant_events; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.merchant_events ENABLE ROW LEVEL SECURITY;

--
-- Name: merchant_report_chrome_specs; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.merchant_report_chrome_specs ENABLE ROW LEVEL SECURITY;

--
-- Name: merchant_report_specs; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.merchant_report_specs ENABLE ROW LEVEL SECURITY;

--
-- Name: merchant_webhook_deliveries; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.merchant_webhook_deliveries ENABLE ROW LEVEL SECURITY;

--
-- Name: merchant_webhook_endpoints; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.merchant_webhook_endpoints ENABLE ROW LEVEL SECURITY;

--
-- Name: notifications; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.notifications ENABLE ROW LEVEL SECURITY;

--
-- Name: payment_attempts; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.payment_attempts ENABLE ROW LEVEL SECURITY;

--
-- Name: payment_links; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.payment_links ENABLE ROW LEVEL SECURITY;

--
-- Name: access_tokens pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.access_tokens TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: adjustments pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.adjustments TO pgw_merchant_rt USING ((EXISTS ( SELECT 1
   FROM public.gl_accounts g
  WHERE ((g.id = adjustments.target_gl_account_id) AND (g.owner_id = NULLIF(current_setting('app.tenant_id'::text, true), ''::text)))))) WITH CHECK ((EXISTS ( SELECT 1
   FROM public.gl_accounts g
  WHERE ((g.id = adjustments.target_gl_account_id) AND (g.owner_id = NULLIF(current_setting('app.tenant_id'::text, true), ''::text))))));

--
-- Name: applications pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.applications TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: cashout_requests pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.cashout_requests TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: disputes pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.disputes TO pgw_merchant_rt USING ((EXISTS ( SELECT 1
   FROM public.payment_attempts pa
  WHERE ((pa.id = disputes.attempt_id) AND (pa.merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))))) WITH CHECK ((EXISTS ( SELECT 1
   FROM public.payment_attempts pa
  WHERE ((pa.id = disputes.attempt_id) AND (pa.merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)))));

--
-- Name: merchant_events pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.merchant_events TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: merchant_report_chrome_specs pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.merchant_report_chrome_specs TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: merchant_report_specs pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.merchant_report_specs TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: merchant_webhook_deliveries pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.merchant_webhook_deliveries TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: merchant_webhook_endpoints pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.merchant_webhook_endpoints TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: notifications pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.notifications TO pgw_merchant_rt USING (((recipient_merchant_id IS NOT NULL) AND (recipient_merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((recipient_merchant_id IS NOT NULL) AND (recipient_merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: payment_attempts pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.payment_attempts TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: payment_links pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.payment_links TO pgw_merchant_rt USING ((EXISTS ( SELECT 1
   FROM public.applications a
  WHERE ((a.id = payment_links.application_id) AND (a.merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))))) WITH CHECK ((EXISTS ( SELECT 1
   FROM public.applications a
  WHERE ((a.id = payment_links.application_id) AND (a.merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)))));

--
-- Name: rm_merchant_daily_stats pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.rm_merchant_daily_stats TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: wallets pgw_tenant_isolation; Type: POLICY; Schema: public; Owner: -
--

CREATE POLICY pgw_tenant_isolation ON public.wallets TO pgw_merchant_rt USING (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid))) WITH CHECK (((merchant_id IS NOT NULL) AND (merchant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)));

--
-- Name: rm_merchant_daily_stats; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.rm_merchant_daily_stats ENABLE ROW LEVEL SECURITY;

--
-- Name: wallets; Type: ROW SECURITY; Schema: public; Owner: -
--

ALTER TABLE public.wallets ENABLE ROW LEVEL SECURITY;

--
-- PostgreSQL database dump complete
--
