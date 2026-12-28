/**
 * Maps server error codes, link unavailability reasons and provider decline codes
 * to calm, reassuring i18n catalogue keys. Raw server text is never displayed.
 * Every returned key exists in `constants/i18nCatalogue.ts` (EN + AR).
 */

type ErrorDetails = Record<string, unknown> | unknown[] | null | undefined;

const asRecord = (details: ErrorDetails): Record<string, unknown> =>
    details && !Array.isArray(details) && typeof details === "object" ? details : {};

const upper = (value: unknown): string => String(value ?? "").trim().toUpperCase();

const CODE_TO_KEY: Record<string, string> = {
    "network-error": "Network Error Try Again",
    RATE_LIMITED: "Too Many Requests",
    TOO_MANY_REQUESTS: "Too Many Requests",
    VALIDATION_ERROR: "Invalid Payment Details",
    INVALID_REQUEST: "Invalid Payment Details",
    INVALID_BODY: "Invalid Payment Details",
    LINK_EXPIRED: "This payment link has expired",
    PAYMENT_LINK_EXPIRED: "This payment link has expired",
    LINK_NOT_FOUND: "This Payment Link Is No Longer Available",
    PAYMENT_LINK_NOT_FOUND: "This Payment Link Is No Longer Available",
    PAYMENT_LINK_NOT_AVAILABLE: "This Payment Link Is No Longer Available",
    LINK_COMPLETED: "This link has already been paid",
    PAYMENT_LINK_COMPLETED: "This link has already been paid",
    LINK_CANCELLED: "This payment link is closed",
    PAYMENT_LINK_CANCELLED: "This payment link is closed",
    ATTEMPT_EXPIRED: "Payment Attempt Expired",
    APP_SUSPENDED: "Payment Temporarily Unavailable",
    PLATFORM_SUSPENDED: "Payment Temporarily Unavailable",
    PAYMENT_LINK_SLOT_UNAVAILABLE: "Payment In Progress",
    PAYMENT_IN_PROGRESS: "Payment In Progress",
    UNKNOWN_IN_PROGRESS: "A payment is being confirmed",
    LINK_SLOTS_IN_PROGRESS: "No payment spots available right now",
    PAYMENT_UNDER_REVIEW: "This payment is being reviewed",
    PAYMENT_CANNOT_BE_PROCESSED: "We could not complete this payment right now",
    MERCHANT_NOT_ACTIVE: "Payments are paused for this store",
    MERCHANT_SUSPENDED: "Payments are paused for this store",
    MERCHANT_BLOCKED: "Payments are currently unavailable for this store",
    MERCHANT_CLOSED: "This store is no longer accepting payments",
    MERCHANT_PENDING: "This store is not ready to accept payments yet",
    APPLICATION_NOT_ACTIVE: "This checkout is temporarily unavailable",
    APPLICATION_SUSPENDED: "This checkout is temporarily unavailable",
    APPLICATION_CLOSED: "This checkout is closed",
    APPLICATION_PENDING: "This checkout is not active yet",
    WALLET_NOT_ACTIVE: "Payments are temporarily paused",
    WALLET_FROZEN: "Payments are temporarily paused",
    WALLET_CLOSED: "This payment destination is no longer active",
    WALLET_PENDING: "This payment destination is not ready yet",
    ENVIRONMENT_PLANE_MISMATCH: "This payment link belongs to a different environment",
    RAIL_NOT_AVAILABLE: "This payment method is currently unavailable",
    NO_ELIGIBLE_ROUTE: "This payment method is currently unavailable",
    GATEWAY_VERSION_NOT_LIVE: "This payment method is currently unavailable",
    RAIL_CONFIGURATION_INCOMPLETE: "This payment method is currently unavailable",
    SANDBOX_ROUTE_ON_LIVE_FORBIDDEN: "This payment method is currently unavailable",
    PROVIDER_POLICY_UNRESOLVED: "This payment method is currently unavailable",
    PROVIDER_IDENTITY_MISMATCH: "This payment method is currently unavailable",
    ATTEMPT_NOT_AWAITING_CUSTOMER: "This payment step is no longer active",
};

const DEFINITIVE_PRE_PROVIDER_CODES: ReadonlySet<string> = new Set([
    "PAYMENT_IN_PROGRESS",
    "PAYMENT_LINK_SLOT_UNAVAILABLE",
    "PAYMENT_LINK_COMPLETED",
    "PAYMENT_LINK_CANCELLED",
    "PAYMENT_LINK_EXPIRED",
    "PAYMENT_LINK_NOT_AVAILABLE",
    "PAYMENT_LINK_NOT_FOUND",
    "LINK_COMPLETED",
    "LINK_CANCELLED",
    "LINK_EXPIRED",
    "LINK_NOT_FOUND",
    "UNKNOWN_IN_PROGRESS",
    "LINK_SLOTS_IN_PROGRESS",
    "MERCHANT_NOT_ACTIVE",
    "MERCHANT_SUSPENDED",
    "MERCHANT_BLOCKED",
    "MERCHANT_CLOSED",
    "MERCHANT_PENDING",
    "APPLICATION_NOT_ACTIVE",
    "APPLICATION_SUSPENDED",
    "APPLICATION_CLOSED",
    "APPLICATION_PENDING",
    "WALLET_NOT_ACTIVE",
    "WALLET_FROZEN",
    "WALLET_CLOSED",
    "WALLET_PENDING",
    "ENVIRONMENT_PLANE_MISMATCH",
]);

const RETRYABLE_RAIL_CODES: ReadonlySet<string> = new Set([
    "RAIL_NOT_AVAILABLE",
    "NO_ELIGIBLE_ROUTE",
    "GATEWAY_VERSION_NOT_LIVE",
    "RAIL_CONFIGURATION_INCOMPLETE",
    "SANDBOX_ROUTE_ON_LIVE_FORBIDDEN",
    "PROVIDER_POLICY_UNRESOLVED",
    "PROVIDER_IDENTITY_MISMATCH",
]);

export const DEFAULT_ERROR_KEY = "Something went wrong";

export const isDefinitivePreProviderRejection = (code: unknown): boolean =>
    DEFINITIVE_PRE_PROVIDER_CODES.has(upper(code));

export const isRetryableRailError = (code: unknown): boolean =>
    RETRYABLE_RAIL_CODES.has(upper(code));

/** Resolves a more specific unavailability reason from a backend error code + details. */
export const resolveUnavailabilityReason = (code: unknown, details?: ErrorDetails): string => {
    const normalized = upper(code);
    const info = asRecord(details);
    if (normalized === "PAYMENT_IN_PROGRESS" || normalized === "PAYMENT_LINK_SLOT_UNAVAILABLE") {
        const detailReason = upper(info.reason);
        if (detailReason === "LINK_COMPLETED") return "LINK_COMPLETED";
        if (detailReason === "UNKNOWN_IN_PROGRESS") return "UNKNOWN_IN_PROGRESS";
        if (detailReason === "LINK_SLOTS_IN_PROGRESS") return "LINK_SLOTS_IN_PROGRESS";
        return "PAYMENT_IN_PROGRESS";
    }
    if (normalized === "PAYMENT_LINK_COMPLETED") return "LINK_COMPLETED";
    if (normalized === "PAYMENT_LINK_CANCELLED") return "LINK_CANCELLED";
    if (normalized === "PAYMENT_LINK_EXPIRED") return "LINK_EXPIRED";
    if (normalized === "MERCHANT_NOT_ACTIVE") {
        const status = upper(info.merchantStatus ?? info.status);
        if (status === "SUSPENDED") return "MERCHANT_SUSPENDED";
        if (status === "REJECTED") return "MERCHANT_BLOCKED";
        if (status === "CLOSED") return "MERCHANT_CLOSED";
        if (status === "PENDING") return "MERCHANT_PENDING";
        return "MERCHANT_NOT_ACTIVE";
    }
    if (normalized === "APPLICATION_NOT_ACTIVE") {
        const status = upper(info.applicationStatus ?? info.status);
        if (status === "SUSPENDED") return "APPLICATION_SUSPENDED";
        if (status === "CLOSED") return "APPLICATION_CLOSED";
        if (status === "PENDING" || status === "DRAFT") return "APPLICATION_PENDING";
        return "APPLICATION_NOT_ACTIVE";
    }
    if (normalized === "WALLET_NOT_ACTIVE") {
        const status = upper(info.walletStatus ?? info.status);
        if (status === "FROZEN") return "WALLET_FROZEN";
        if (status === "CLOSED") return "WALLET_CLOSED";
        if (status === "PENDING") return "WALLET_PENDING";
        return "WALLET_NOT_ACTIVE";
    }
    return normalized;
};

export type UnavailabilityCopy = {
    titleKey: string;
    bodyKey: string;
    icon: string;
    tone: "info" | "success" | "warning" | "neutral";
    canRefresh: boolean;
};

/** Calm, non-alarming screen copy for every link/slot/commerce unavailable state. */
export const unavailabilityCopyFor = (reason: unknown, details?: ErrorDetails): UnavailabilityCopy => {
    const resolved = resolveUnavailabilityReason(reason, details);
    switch (resolved) {
        case "LINK_COMPLETED":
            return {
                titleKey: "This link has already been paid",
                bodyKey: "All available payments for this link are complete. No further payment is needed.",
                icon: "mdi-check-circle-outline",
                tone: "success",
                canRefresh: false,
            };
        case "PAYMENT_IN_PROGRESS":
            return {
                titleKey: "A payment is currently in progress",
                bodyKey: "Someone has already started paying this link. Please wait a moment and refresh to check if it becomes available again.",
                icon: "mdi-clock-outline",
                tone: "info",
                canRefresh: true,
            };
        case "UNKNOWN_IN_PROGRESS":
            return {
                titleKey: "A payment is being confirmed",
                bodyKey: "A recent payment on this link is still being confirmed with the provider. Please check back shortly before paying again.",
                icon: "mdi-progress-clock",
                tone: "warning",
                canRefresh: true,
            };
        case "LINK_SLOTS_IN_PROGRESS":
            return {
                titleKey: "No payment spots available right now",
                bodyKey: "Earlier payments are complete and the remaining spot is currently in progress. Please check back shortly.",
                icon: "mdi-account-clock-outline",
                tone: "info",
                canRefresh: true,
            };
        case "LINK_EXPIRED":
            return {
                titleKey: "This payment link has expired",
                bodyKey: "The time window for this link has passed. Please ask the merchant for a new link if you still need to pay.",
                icon: "mdi-calendar-clock-outline",
                tone: "neutral",
                canRefresh: false,
            };
        case "LINK_CANCELLED":
            return {
                titleKey: "This payment link is closed",
                bodyKey: "The merchant closed this payment link. Please contact the merchant if you need help.",
                icon: "mdi-link-off",
                tone: "neutral",
                canRefresh: false,
            };
        case "MERCHANT_SUSPENDED":
        case "MERCHANT_BLOCKED":
        case "MERCHANT_CLOSED":
        case "MERCHANT_PENDING":
        case "MERCHANT_NOT_ACTIVE":
            return {
                titleKey: CODE_TO_KEY[resolved] ?? "Payments are paused for this store",
                bodyKey: "This store isn't accepting payments right now. Please contact the merchant for assistance.",
                icon: "mdi-storefront-outline",
                tone: "warning",
                canRefresh: false,
            };
        case "APPLICATION_SUSPENDED":
        case "APPLICATION_CLOSED":
        case "APPLICATION_PENDING":
        case "APPLICATION_NOT_ACTIVE":
            return {
                titleKey: CODE_TO_KEY[resolved] ?? "This checkout is temporarily unavailable",
                bodyKey: "Payments for this app are paused at the moment. Please try again later or contact the merchant.",
                icon: "mdi-pause-circle-outline",
                tone: "warning",
                canRefresh: false,
            };
        case "WALLET_FROZEN":
        case "WALLET_CLOSED":
        case "WALLET_PENDING":
        case "WALLET_NOT_ACTIVE":
            return {
                titleKey: CODE_TO_KEY[resolved] ?? "Payments are temporarily paused",
                bodyKey: "The merchant's receiving account can't accept payments right now. Please contact the merchant before trying again.",
                icon: "mdi-wallet-outline",
                tone: "warning",
                canRefresh: false,
            };
        case "ENVIRONMENT_PLANE_MISMATCH":
            return {
                titleKey: "This payment link belongs to a different environment",
                bodyKey: "Please open this link using the checkout address provided by the merchant.",
                icon: "mdi-swap-horizontal-circle-outline",
                tone: "info",
                canRefresh: false,
            };
        default:
            return {
                titleKey: "This Payment Link Is No Longer Available",
                bodyKey: "Please ask the merchant for a new payment link if you still need to pay.",
                icon: "mdi-information-outline",
                tone: "neutral",
                canRefresh: true,
            };
    }
};

/** Maps a safe provider decline code to a calm, clear customer-facing message key. */
export const declineMessageKey = (canonicalError: unknown): string => {
    switch (upper(canonicalError)) {
        case "INSUFFICIENT_FUNDS":
            return "Your account doesn't have enough balance for this payment. Please add funds or try another method.";
        case "LIMIT_EXCEEDED":
            return "This amount exceeds your account limit. Please check your limit or try another method.";
        case "ACCOUNT_FROZEN":
        case "ACCOUNT_CLOSED":
            return "Your account can't be used for payments right now. Please contact your provider or try another method.";
        case "ACCOUNT_NOT_FOUND":
            return "We couldn't verify those account details. Please check them and try again.";
        case "CARD_EXPIRED":
            return "This card has expired. Please use another card or payment method.";
        case "INVALID_PIN":
            return "The PIN you entered was incorrect. Please try again.";
        case "INVALID_CARD":
            return "Those card details couldn't be accepted. Please check them or try another method.";
        case "INVALID_CREDENTIALS":
            return "Those payment details couldn't be verified. Please check them and try again.";
        case "OTP_EXPIRED":
            return "The verification code expired before it was confirmed. You can try again.";
        case "OTP_ATTEMPTS_EXCEEDED":
            return "Too many incorrect codes were entered. You can start a new payment attempt.";
        case "TRANSACTION_NOT_PERMITTED":
            return "Your provider didn't permit this transaction. Please contact your provider or try another method.";
        case "DUPLICATE_TRANSACTION":
            return "A similar payment was already submitted. Please check your statement before trying again.";
        case "USER_CANCELLED":
            return "You cancelled this payment. You can try another method.";
        default:
            return "The payment was declined by your provider. Please check your details or try another method.";
    }
};

export const errorKeyForCode = (code: unknown, status?: unknown, details?: ErrorDetails): string => {
    const resolved = resolveUnavailabilityReason(code, details);
    const normalized = typeof code === "string" ? code : "";
    const mapped = CODE_TO_KEY[resolved] ?? CODE_TO_KEY[normalized] ?? CODE_TO_KEY[normalized.toUpperCase()];
    if (mapped) {
        return mapped;
    }
    if (status === 429) {
        return "Too Many Requests";
    }
    if (status === 400 || status === 422) {
        return "Invalid Payment Details";
    }
    return DEFAULT_ERROR_KEY;
};

export const ERROR_CATALOGUE_KEYS: readonly string[] = [...new Set([...Object.values(CODE_TO_KEY), DEFAULT_ERROR_KEY])];
