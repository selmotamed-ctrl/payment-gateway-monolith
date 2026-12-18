export const COLLECTION_MODES = [
  "OTP_PULL",
  "QR_DISPLAY",
  "PUSH_APPROVAL",
  "PAY_CODE",
  "DEEP_LINK",
  "REDIRECT",
  "EMBEDDED",
  "HYBRID",
] as const;

export const FAILURE_PHASES = ["INITIATE", "SUBMIT", "VERIFY", "WEBHOOK", "REFUND"] as const;

export const FAILURE_MODES = [
  "TERMINAL_DECLINE_INSUFFICIENT_FUNDS",
  "LIMIT_EXCEEDED_CUSTOMER_CEILING",
  "WRONG_OTP_RETRYABLE",
  "HTTP_500_GATEWAY_FAULT",
  "TIMEOUT_HANG_ABOVE_STEP_TTL",
  "SOCKET_RESET_MID_STREAM",
  "MALFORMED_OR_UNMAPPED_200_BODY",
  "RATE_LIMIT_HTTP_429",
  "AMOUNT_ROUNDING_MISMATCH",
  "CONFLICTING_WEBHOOK_VS_INQUIRY",
] as const;

export const SCENARIO_PRESETS = ["healthy", "clean", "flaky", "timeout_on_confirm", "outage"] as const;

export const FAILURE_PHASE_KEYS: Record<string, string> = {
  INITIATE: "Initiating phase",
  SUBMIT: "Submission phase",
  VERIFY: "Verification phase",
  WEBHOOK: "Webhook phase",
  REFUND: "Refund phase",
};

export const FAILURE_MODE_KEYS: Record<string, string> = {
  TERMINAL_DECLINE_INSUFFICIENT_FUNDS: "Terminal decline (insufficient funds)",
  LIMIT_EXCEEDED_CUSTOMER_CEILING: "Limit exceeded (customer ceiling)",
  WRONG_OTP_RETRYABLE: "Wrong OTP (retryable)",
  HTTP_500_GATEWAY_FAULT: "HTTP 500 gateway fault",
  TIMEOUT_HANG_ABOVE_STEP_TTL: "Timeout hang above step TTL",
  SOCKET_RESET_MID_STREAM: "Socket reset mid-stream",
  MALFORMED_OR_UNMAPPED_200_BODY: "Malformed or unmapped 200 body",
  RATE_LIMIT_HTTP_429: "Rate limit HTTP 429",
  AMOUNT_ROUNDING_MISMATCH: "Amount rounding mismatch",
  CONFLICTING_WEBHOOK_VS_INQUIRY: "Conflicting webhook vs inquiry",
};

export const SCENARIO_PRESET_KEYS: Record<string, string> = {
  healthy: "Healthy baseline",
  clean: "Clean",
  flaky: "Flaky",
  timeout_on_confirm: "Timeout on confirm",
  outage: "Outage",
};

export const COLLECTION_MODE_KEYS: Record<string, string> = {
  OTP_PULL: "OTP pull",
  QR_DISPLAY: "QR display",
  PUSH_APPROVAL: "Push approval",
  PAY_CODE: "Pay code",
  DEEP_LINK: "Deep link",
  REDIRECT: "Redirect",
  EMBEDDED: "Embedded",
  HYBRID: "Hybrid",
};

export const TRANSACTION_STATUS_KEYS: Record<string, string> = {
  INITIATED: "Initiated",
  AWAITING_ACTION: "Awaiting action",
  AWAITING_CUSTOMER: "Awaiting customer",
  AUTHORIZED: "Authorized",
  PAID: "Paid",
  SUCCEEDED: "Succeeded",
  CAPTURED: "Captured",
  PARTIALLY_REFUNDED: "Partially refunded",
  REFUNDED: "Refunded",
  FAILED: "Failed",
  CANCELLED: "Cancelled",
  VOIDED: "Voided",
  EXPIRED: "Expired",
  UNKNOWN_SIMULATED: "Unknown (simulated)",
};

export const ACCOUNT_STATUS_KEYS: Record<string, string> = {
  ACTIVE: "Active",
  FROZEN: "Frozen",
  EXPIRED: "Expired",
  BLOCKED: "Blocked",
};

export const INSTRUMENT_TYPE_KEYS: Record<string, string> = {
  MOBILE_WALLET: "Mobile wallet",
  BANK_ACCOUNT: "Bank account",
  CARD: "Card",
  VOUCHER: "Voucher",
};

export const DELIVERY_STATE_KEYS: Record<string, string> = {
  QUEUED: "Queued",
  SENT: "Sent",
  FAILED: "Failed",
};

export const CREDENTIAL_STATUS_KEYS: Record<string, string> = {
  ACTIVE: "Active",
  REVOKED: "Revoked",
  EXPIRED: "Expired",
};

export const CREDENTIAL_SCHEME_KEYS: Record<string, string> = {
  API_KEY: "API key",
  BEARER: "Bearer token",
  PERMANENT_TOKEN: "Permanent token authentication",
  HMAC: "HMAC signature",
  REQUEST_SIGNATURE: "HMAC signature",
  BASIC: "Basic authentication",
  TOKEN_ENDPOINT: "Token endpoint authentication",
  MUTUAL_TLS: "Mutual TLS authentication",
};

export const ACCOUNT_STATUSES = ["ACTIVE", "FROZEN", "EXPIRED", "BLOCKED"] as const;
export const INSTRUMENT_TYPES = ["MOBILE_WALLET", "BANK_ACCOUNT", "CARD", "VOUCHER"] as const;
export const QUICK_PRESETS = ["SET_ZERO", "SET_LINK_AMOUNT", "TOP_UP_5000", "RESET_DAILY_SPENT"] as const;

export const QUICK_PRESET_KEYS: Record<string, string> = {
  SET_ZERO: "Set balance to zero",
  SET_LINK_AMOUNT: "Set balance to link amount",
  TOP_UP_5000: "Top up 5,000 LYD",
  RESET_DAILY_SPENT: "Reset daily spend",
};

export const WEBHOOK_EVENTS = [
  "payment.paid",
  "payment.failed",
  "payment.refunded",
  "payment.cancelled",
  "payment.voided",
  "payment.reversed",
  "transaction.pending",
  "DISPUTE_OPENED",
] as const;

/** Provider credentials accepted by the portal: API key, bearer token or HMAC signature. */
export const CREDENTIAL_SCHEMES = ["API_KEY", "BEARER", "HMAC"] as const;

export const CREDENTIAL_EXPIRY_MAX_SECONDS = 31_536_000;

export const AUTH_PROFILE_KEYS: Record<string, string> = {
  API_KEY: "API key authentication",
  BASIC: "Basic authentication",
  MUTUAL_TLS: "Mutual TLS authentication",
  PERMANENT_TOKEN: "Permanent token authentication",
  REQUEST_SIGNATURE: "Request signature authentication",
  TOKEN_ENDPOINT: "Token endpoint authentication",
};

export const FEATURE_KEYS: Record<string, string> = {
  partialRefund: "Partial refund",
  fullRefund: "Full refund",
  void: "Void",
  capture: "Capture",
  cancel: "Cancel",
  reversal: "Reversal",
  disputeChargeback: "Dispute / chargeback",
  webhooks: "Webhooks",
  idempotency: "Idempotency",
  recurring: "Recurring payments",
  hostedCheckout: "Hosted checkout",
  embeddedWidget: "Embedded widget",
  qr: "QR code",
  payCode: "Pay code",
  deepLink: "Deep link",
  pushApproval: "Push approval",
  sdk: "SDK",
  multipleCurrencies: "Multiple currencies",
};

export const PROVIDER_STATUS_KEYS: Record<string, string> = {
  supported: "Supported",
  beta: "Beta",
  deprecated: "Deprecated",
  planned: "Planned",
};

export const statusLabelKey = (status: string | null | undefined): string | null => {
  const normalized = String(status ?? "").trim().toUpperCase();
  return TRANSACTION_STATUS_KEYS[normalized] ?? null;
};

export const phaseLabelKey = (phase: string | null | undefined): string =>
  FAILURE_PHASE_KEYS[String(phase ?? "").trim().toUpperCase()] ?? "";

export const failureModeLabelKey = (mode: string | null | undefined): string =>
  FAILURE_MODE_KEYS[String(mode ?? "").trim().toUpperCase()] ?? "";

export const collectionModeKey = (mode: string | null | undefined): string =>
  COLLECTION_MODE_KEYS[String(mode ?? "").trim().toUpperCase()] ?? "";
