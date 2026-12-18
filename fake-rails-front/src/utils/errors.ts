import { ApiRequestError } from "./api";

export type Translate = (key: string, params?: Record<string, unknown>) => string;

const ERROR_KEYS: Record<string, string> = {
  INVALID_CREDENTIALS: "Invalid username or password",
  TOO_MANY_ATTEMPTS: "Too many failed attempts. Try again later.",
  UNAUTHENTICATED: "Your session has expired. Sign in again.",
  TRANSACTION_STATE_INVALID: "This action is not allowed in the transaction's current state.",
  INVALID_STATE: "This state transition is not allowed.",
  FAKE_ACCOUNT_NOT_FOUND: "Account not found.",
  FAKE_ACCOUNT_EXISTS: "An account with this rail and identifier already exists.",
  NEGATIVE_ACCOUNT_BALANCE: "The test account balance cannot be negative.",
  NEGATIVE_DAILY_LIMIT: "The daily limit and spent amount cannot be negative.",
  CREDENTIAL_NOT_FOUND: "Credential not found.",
  CREDENTIAL_ALREADY_REVOKED: "A revoked credential cannot be rotated.",
  PROVIDER_CREDENTIAL_EXPIRED: "The provider credential has expired.",
  PROVIDER_CREDENTIAL_REVOKED: "The provider credential has been revoked.",
  PROVIDER_CREDENTIAL_SCOPE_DENIED: "The provider credential is not valid for this scope.",
  PROVIDER_AUTH_REQUIRED: "Provider authentication is required.",
  PROVIDER_AUTH_INVALID: "The provider credential is invalid.",
  UNKNOWN_RAIL: "Unknown provider rail.",
  UNKNOWN_PROVIDER: "Unknown provider.",
  UNKNOWN_PRESET: "Unknown preset.",
  INVALID_BODY: "The request data is invalid.",
  INVALID_PROVIDER: "Choose a valid provider code.",
  INVALID_CREDENTIAL_SCHEME: "Choose a valid credential scheme.",
  INVALID_EXPIRY: "The expiry must be between 1 second and 1 year.",
  INVALID_EXECUTION_PLANE: "The execution plane must be SANDBOX or LIVE.",
  INVALID_WINDOW: "The statement date window is invalid.",
  RUN_ID_REQUIRED: "Run ID is required.",
  GLOBAL_ACCOUNT_READONLY: "Shared preset accounts cannot be restored from this screen.",
  FAKE_ACCOUNT_PRESET_NOT_FOUND: "This account has no shared preset to restore.",
  HOSTED_ACTION_TOKEN_REQUIRED: "The hosted session action token is missing or has expired.",
  HOSTED_ACTION_TOKEN_INVALID: "The hosted session action token is missing or has expired.",
  DELIVERY_NOT_FOUND: "Webhook delivery not found.",
  TRANSACTION_NOT_FOUND: "Transaction not found.",
  STATEMENT_NOT_FOUND: "Statement not found.",
  FAKE_TX_NOT_FOUND: "Transaction not found.",
  REFUND_EXCEEDS_CAPTURED_AMOUNT: "Refund would exceed the captured amount.",
  COLLECTION_MODE_NOT_SIMULATABLE: "QR and push simulation is only available for open async attempts.",
  OTP_REQUIRED: "An OTP is required for this payment.",
  INVALID_AMOUNT: "The amount is invalid.",
  AMOUNT_INVALID: "The amount is invalid.",
  AMOUNT_PROFILE_INVALID: "The amount is not valid for this provider's amount profile.",
  INVALID_OTP: "The OTP you entered is not valid.",
  OTP_ATTEMPTS_EXCEEDED: "Too many incorrect OTP attempts.",
  CAPTURE_HOLD_NOT_ACTIVE: "Capture requires an active held test-customer account hold.",
  HOLD_NOT_CAPTURABLE: "Only held holds can be captured.",
  CAPTURE_EXCEEDS_AVAILABLE: "The captured amount exceeds the available test balance.",
  ACCOUNT_BLOCKED: "This test account is blocked.",
  ACCOUNT_EXPIRED: "This test account has expired.",
  INVALID_REQUEST: "The request is invalid.",
  UNKNOWN_ACTION: "Unknown action.",
  UNKNOWN_GATEWAY: "Unknown gateway.",
  UNKNOWN_RAIL_ENDPOINT: "Unknown rail endpoint.",
  UNKNOWN_REFERENCE: "Unknown transaction reference.",
  INVALID_IDEMPOTENCY_KEY: "The Idempotency-Key header is invalid.",
  IDEMPOTENCY_KEY_CONFLICT: "This Idempotency-Key was already used with a different request.",
  IDEMPOTENCY_CONFLICT: "A request with this Idempotency-Key is still in progress or conflicts.",
  INVALID_SIGNATURE: "The request signature is invalid.",
  NOT_FOUND: "The requested record was not found.",
  SERVER_ERROR: "The Fake Rails service returned an internal error.",
  REQUEST_FAILED: "The request failed. Please try again.",
  NETWORK_ERROR: "Cannot reach the Fake Rails service.",
  DOWNLOAD_FAILED: "Statement generation failed.",
  STEP_LIMIT: "Too many items were requested.",
  PAGE_OUT_OF_RANGE: "The requested page is out of range.",
};

export const describeError = (caught: unknown, t: Translate): string => {
  if (caught instanceof ApiRequestError) {
    const key = ERROR_KEYS[caught.code];
    if (key) return t(key);
    if (caught.message) return caught.message;
    return caught.code;
  }
  if (caught instanceof Error && caught.message) return caught.message;
  if (typeof caught === "string" && caught) return caught;
  return t("Something went wrong");
};

export const errorCode = (caught: unknown): string => (caught instanceof ApiRequestError ? caught.code : "");
