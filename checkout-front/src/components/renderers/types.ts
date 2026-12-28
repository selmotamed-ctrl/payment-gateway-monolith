export type RailFieldInputType = "text" | "numeric" | "phone" | "wallet_id" | "otp" | "select";

export type RailFieldDescriptor = {
    key: string;
    labelAr: string;
    labelEn: string;
    inputType: RailFieldInputType;
    required: boolean;
    regex?: string | null;
    minLength?: number | null;
    maxLength?: number | null;
    options?: string[];
    sensitivity?: "NORMAL" | "SENSITIVE" | "PAN";
    placeholderAr?: string | null;
    placeholderEn?: string | null;
};

export type RailTroubleshootingAr = {
    q_ar: string;
    a_ar: string;
};

export type RailTroubleshootingEn = {
    q_en: string;
    a_en: string;
};

export type RailHelpGuide = {
    steps_ar: string[];
    steps_en: string[];
    prerequisites_ar: string[];
    prerequisites_en: string[];
    troubleshooting_ar: RailTroubleshootingAr[];
    troubleshooting_en: RailTroubleshootingEn[];
};

export type RailDescriptor = {
    fee?: { totalCharged: string; payerSurcharge: string };
    code: string;
    displayNameAr: string;
    displayNameEn: string;
    collectionMode: string;
    minAmount?: string | null;
    maxAmount?: string | null;
    currency?: string | null;
    icon?: string | null;
    fields: RailFieldDescriptor[];
    helpGuide?: RailHelpGuide | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    executionPlane?: string | null;
    providerIdentity?: Record<string, unknown> | null;
    provider?: Record<string, unknown> | null;
    providerFamily?: string | null;
    badgeKey?: string | null;
    sandboxInspectorEnabled?: boolean | null;
    routes?: Array<{
        routeId?: string;
        providerSource?: string | null;
        providerEnvironment?: string | null;
        providerFamily?: string | null;
        executionPlane?: string | null;
        badgeKey?: string | null;
        provider?: Record<string, unknown> | null;
        sandboxInspectorEnabled?: boolean | null;
        gatewayCode?: string | null;
        [key: string]: unknown;
    }>;
};

export type SupportPlatformContact = {
    phone: string | null;
    whatsapp: string | null;
    email: string | null;
};

export type SupportMerchantContact = {
    phone: string | null;
    email: string | null;
    tradeName: string;
};

export type SupportFaqItem = {
    q_ar: string | null;
    a_ar: string | null;
    q_en: string | null;
    a_en: string | null;
};

export type SupportConfig = {
    enabled: boolean;
    working_hours_ar: string | null;
    working_hours_en: string | null;
    platform: SupportPlatformContact | null;
    merchant: SupportMerchantContact | null;
    faq_items: SupportFaqItem[];
    channels: string[];
};

export type FeeBearerMode = "MERCHANT_ABSORBS" | "PAYER_SURCHARGE" | "SPLIT";

export type SandboxAccountItem = {
    id: string;
    railCode: string;
    gatewayCode: string;
    instrumentType: string;
    identifier: string;
    holderName: string;
    secretPin: string;
    expiry: string | null;
    availableBalanceLyd: string;
    reservedBalanceLyd: string;
    dailyLimitLyd: string;
    dailySpentLyd: string;
    status: string;
    staticOtp?: string | null;
    notes?: string | null;
    dailySpentDate?: string | null;
    merchantId?: string | null;
};

export type SandboxActiveSecrets = {
    ourReference: string;
    providerReference: string;
    expectedOtp: string | null;
    collectionMode: string;
    boundAccountIdentifier: string | null;
    boundAccountBalanceAfterHoldLyd: string | null;
    heldAmountLyd: string | null;
    canSimulateMobilePushOrQrApproval: boolean;
    qrPayload?: string | null;
    deepLinkUrl?: string | null;
    redirectUrl?: string | null;
    expiresAt?: string | null;
    recentWireEvents?: Array<{
        phase: string;
        status: number | null;
        fault: string | null;
        durationMs: number | null;
        createdAt: string;
    }>;
};

export type SandboxInspectorPayload = {
    enabled: boolean;
    mode: string;
    unlocked: boolean;
    unavailable?: string | null;
    railAccounts: SandboxAccountItem[];
    activeAttemptSecrets: SandboxActiveSecrets | null;
};

export type PayLinkSummary = {
    env?: "LIVE" | "SANDBOX";
    executionPlane?: "LIVE" | "SANDBOX" | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    providerIdentity?: Record<string, unknown> | null;
    provider?: Record<string, unknown> | null;
    testMode?: boolean | null;
    testModeNotice?: string | { key?: string; [key: string]: unknown } | null;
    sandboxInspectorEnabled?: boolean | null;
    testHelperEnabled?: boolean | null;
    sandboxInspector?: SandboxInspectorPayload | null;
    linkKey: string;
    merchantTradeName: string;
    merchantLogoUrl?: string | null;
    title?: string | null;
    description?: string | null;
    amount: string;
    currency: string;
    feeBearerMode: FeeBearerMode;
    baseAmount: string;
    feeAmount: string;
    totalAmount: string;
    merchantAmount: string;
    splitPercent?: string | null;
    visibleRails: RailDescriptor[];
    expiresAt?: string | null;
    status: string;
    canPay?: boolean;
    unavailabilityReason?: string | null;
    entityStatus?: string | null;
    infiniteUse?: boolean;
    useCount?: number;
    confirmedCount?: number;
    activeLockedCount?: number;
    unknownCount?: number;
    availableSlots?: number | null;
    redirectUrl?: string | null;
    allowlistedRedirectHosts?: string[];
    supportConfig?: SupportConfig | null;
};

export type AttemptStatus =
    | "CREATED"
    | "INITIATING"
    | "AWAITING_CUSTOMER"
    | "AUTHORIZING"
    | "VERIFYING"
    | "UNKNOWN"
    | "SUCCEEDED"
    | "FAILED"
    | "EXPIRED"
    | "CANCELLED"
    | "BLOCKED"
    | "PARTIALLY_REFUNDED"
    | "REFUNDED"
    | "DISPUTED";

export type OtpClientAction = {
    kind: "SHOW_OTP_FORM";
    otp_length: number;
    max_attempts: number;
    resend_cooldown_seconds: number;
    expires_at: string;
    masked_phone?: string | null;
};

export type RedirectClientAction = {
    kind: "HTTP_REDIRECT";
    method: "GET" | "POST_FORM";
    url: string;
    form_fields?: Record<string, string>;
    target?: string | null;
    return_token?: string | null;
};

export type EmbeddedClientAction = {
    kind: "RENDER_EMBEDDED";
    sdk_driver: string;
    script_urls: string[];
    script_sri_hashes: string[];
    config: Record<string, unknown>;
    allowed_origins: string[];
    iframe_sandbox: string;
    iframe_src?: string | null;
};

export type QrOrCodeClientAction = {
    kind: "SHOW_QR_OR_CODE";
    qr_payload: string;
    pay_code?: string | null;
    instructions_ar: string;
    instructions_en: string;
    expires_at: string;
    deep_link_url?: string | null;
};

export type PushOrTransferClientAction = {
    kind: "SHOW_PUSH_OR_TRANSFER";
    wallet_hint: string;
    destination_account: string;
    payment_reference: string;
    instructions_ar: string;
    instructions_en: string;
    proof_upload_allowed: boolean;
    expires_at: string;
    cancel_supported: boolean;
};

export type ClientAction =
    | OtpClientAction
    | RedirectClientAction
    | EmbeddedClientAction
    | QrOrCodeClientAction
    | PushOrTransferClientAction;

export type AttemptSnapshot = {
    amount?: string;
    currency?: string;
    attemptId: string;
    reference: string;
    status: AttemptStatus;
    substatus?: string | null;
    canonicalError?: string | null;
    clientAction?: ClientAction | null;
    publicOutputs?: Record<string, unknown>;
    otpAttempts?: number;
    createdAt?: string;
    updatedAt?: string;
};

export type InitiateResponse = {
    attemptId: string;
    reference: string;
    status: AttemptStatus;
    canonicalError?: string | null;
    hold?: boolean;
    clientAction: ClientAction;
};

export const TERMINAL_STATUSES: AttemptStatus[] = [
    "SUCCEEDED",
    "FAILED",
    "EXPIRED",
    "CANCELLED",
    "BLOCKED",
    "PARTIALLY_REFUNDED",
    "REFUNDED",
    "DISPUTED",
];

export const PENDING_STATUSES: AttemptStatus[] = [
    "CREATED",
    "INITIATING",
    "AWAITING_CUSTOMER",
    "AUTHORIZING",
    "VERIFYING",
    "UNKNOWN",
];
