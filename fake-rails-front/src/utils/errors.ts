import { ApiRequestError } from "./api";

export type Translate = (key: string, params?: Record<string, unknown>) => string;

const ERROR_KEYS: Record<string, string> = {
  INVALID_CREDENTIALS: "Invalid username or password",
  TOO_MANY_ATTEMPTS: "Too many failed attempts. Try again later.",
  UNAUTHENTICATED: "Your session has expired. Sign in again.",
  TRANSACTION_STATE_INVALID: "This action is not allowed in the transaction's current state.",
  INVALID_STATE: "This state transition is not allowed.",
  FAKE_ACCOUNT_NOT_FOUND: "Account not found.",
  CREDENTIAL_NOT_FOUND: "Credential not found.",
  UNKNOWN_RAIL: "Unknown provider rail.",
  UNKNOWN_PROVIDER: "Unknown provider.",
  UNKNOWN_PRESET: "Unknown preset.",
  INVALID_BODY: "The request data is invalid.",
  INVALID_PROVIDER: "Choose a valid provider code.",
  INVALID_CREDENTIAL_SCHEME: "Choose a valid credential scheme.",
  INVALID_EXPIRY: "The expiry must be between 1 second and 1 year.",
  RUN_ID_REQUIRED: "Run ID is required.",
  GLOBAL_ACCOUNT_READONLY: "Shared preset accounts cannot be restored from this screen.",
  FAKE_ACCOUNT_PRESET_NOT_FOUND: "This account has no shared preset to restore.",
  HOSTED_ACTION_TOKEN_REQUIRED: "The hosted session action token is missing or has expired.",
  HOSTED_ACTION_TOKEN_INVALID: "The hosted session action token is missing or has expired.",
  DELIVERY_NOT_FOUND: "Webhook delivery not found.",
  TRANSACTION_NOT_FOUND: "Transaction not found.",
  FAKE_TX_NOT_FOUND: "Transaction not found.",
  NOT_FOUND: "The requested record was not found.",
  SERVER_ERROR: "The Fake Rails service returned an internal error.",
  REQUEST_FAILED: "The request failed. Please try again.",
  NETWORK_ERROR: "Cannot reach the Fake Rails service.",
  DOWNLOAD_FAILED: "Statement generation failed.",
  INVALID_WINDOW: "The statement date window is invalid.",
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
