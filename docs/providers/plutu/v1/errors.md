<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Errors — Plutu

Provider errors use a stable envelope with a machine-readable code, a human-readable message and the provider reference when available.

## Error envelope

```json
{
  "codeField": "error",
  "aliasCodeField": "error_code",
  "messageField": "message",
  "statusField": "status",
  "successField": "success",
  "actionCodeField": "ActionCode",
  "referenceField": "reference",
  "httpStatuses": [
    200,
    400,
    401,
    403,
    404,
    409,
    429,
    500,
    502,
    503,
    504
  ],
  "notes": "Provider-shaped errors: retryable OTP/terminal declines may be HTTP 200 with status AWAITING_CUSTOMER/FAILED; auth/validation/state errors use 4xx/5xx."
}
```

## Error catalogue

| Code | HTTP status | Retryable | Canonical error | Classification | Description |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | VALIDATION | Request body, query or path validation failed. |
| `AMOUNT_INVALID` | 400 | No | VALIDATION | VALIDATION | Amount is malformed, out of range or does not match the provider amount profile. |
| `UNSUPPORTED_CURRENCY` | 400 | No | VALIDATION | VALIDATION | Currency is not supported by this provider contract. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | AUTHENTICATION | Missing or invalid provider credential. |
| `FORBIDDEN_CREDENTIAL` | 403 | No | AUTHORIZATION | AUTHORIZATION | Credential is valid but lacks the required scope, or is bound to another plane/merchant. |
| `UNKNOWN_GATEWAY` | 404 | No | NOT_FOUND | LOOKUP | Unknown provider/gateway code. |
| `UNKNOWN_RAIL_ENDPOINT` | 404 | No | NOT_FOUND | LOOKUP | Unknown endpoint for this provider. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | LOOKUP | No payment exists for the supplied reference. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | STATE | Operation is not valid for the payment's current lifecycle state. |
| `IDEMPOTENCY_CONFLICT` | 409 | No | IDEMPOTENCY_CONFLICT | IDEMPOTENCY | Idempotency-Key was reused with a different request body. |
| `WEBHOOK_URL_NOT_ALLOWED` | 400 | No | VALIDATION | VALIDATION | Webhook URL host is not on the allowed delivery list. |
| `INVALID_OTP` | 200 | Yes | RETRYABLE_OTP | RETRYABLE_OTP | The OTP is incorrect; the attempt returns to AWAITING_CUSTOMER while attempts remain. |
| `WRONG_OTP` | 200 | Yes | RETRYABLE_OTP | RETRYABLE_OTP | Alias code for an incorrect OTP. |
| `OTP_ATTEMPTS_EXCEEDED` | 409 | No | TERMINAL_DECLINE | TERMINAL_DECLINE | Maximum OTP attempts reached; the payment is declined. |
| `INSUFFICIENT_FUNDS` | 200 | No | TERMINAL_DECLINE | TERMINAL_DECLINE | Simulated customer account has insufficient funds. |
| `LIMIT_EXCEEDED` | 200 | No | LIMIT_EXCEEDED | LIMIT_EXCEEDED | Simulated customer daily limit exceeded. |
| `ACCOUNT_FROZEN` | 200 | No | TERMINAL_DECLINE | TERMINAL_DECLINE | Simulated customer account is frozen. |
| `ACCOUNT_EXPIRED` | 200 | No | TERMINAL_DECLINE | TERMINAL_DECLINE | Simulated customer account/instrument is expired. |
| `ACCOUNT_BLOCKED` | 200 | No | TERMINAL_DECLINE | TERMINAL_DECLINE | Simulated customer account is blocked. |
| `NOT_REFUNDABLE` | 409 | No | INVALID_STATE | STATE | The payment is not captured/settled and cannot be refunded. |
| `REFUND_EXCEEDS_CAPTURED_AMOUNT` | 409 | No | INVALID_STATE | STATE | Cumulative refunds would exceed the captured amount. |
| `CAPTURE_EXCEEDS_AVAILABLE` | 409 | No | INVALID_STATE | STATE | Capture amount exceeds the remaining held/authorized amount. |
| `CAPTURE_HOLD_NOT_ACTIVE` | 409 | No | INVALID_STATE | STATE | The hold is released/expired/not open and cannot be captured. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | TRANSIENT | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | GATEWAY_FAULT | Simulated upstream timeout/hang. |
| `IDEMPOTENCY_IN_PROGRESS` | 409 | Yes | IDEMPOTENCY_IN_PROGRESS | IDEMPOTENCY | A request with this Idempotency-Key is still in progress; retry after it completes. |
| `OTP_REQUIRED` | 400 | No | VALIDATION | VALIDATION | An OTP is required to confirm this OTP-pull or hybrid transaction. |
| `INVALID_WINDOW` | 400 | No | VALIDATION | VALIDATION | Statement from/to window is malformed or from is after to. |

## Per-endpoint error maps

| Endpoint | Error codes |
| :--- | :--- |
| `initiate_edfali` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `ACCOUNT_EXPIRED`, `ACCOUNT_BLOCKED`, `WEBHOOK_URL_NOT_ALLOWED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `submit_edfali` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_OTP`, `WRONG_OTP`, `OTP_ATTEMPTS_EXCEEDED`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT`, `OTP_REQUIRED` |
| `initiate_sadad` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `ACCOUNT_EXPIRED`, `ACCOUNT_BLOCKED`, `WEBHOOK_URL_NOT_ALLOWED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `submit_sadad` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_OTP`, `WRONG_OTP`, `OTP_ATTEMPTS_EXCEEDED`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT`, `OTP_REQUIRED` |
| `initiate_redirect` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `ACCOUNT_EXPIRED`, `ACCOUNT_BLOCKED`, `WEBHOOK_URL_NOT_ALLOWED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `verify` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `credential_check` | `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `pre_initiate` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `RATE_LIMITED`, `GATEWAY_FAULT` |
| `cancel` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT` |
| `void` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT` |
| `capture` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `CAPTURE_EXCEEDS_AVAILABLE`, `CAPTURE_HOLD_NOT_ACTIVE`, `GATEWAY_FAULT` |
| `refund` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `NOT_REFUNDABLE`, `INVALID_STATE`, `REFUND_EXCEEDS_CAPTURED_AMOUNT`, `GATEWAY_FAULT`, `TIMEOUT` |
| `reversal` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT` |
| `statement` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `INVALID_WINDOW` |

Provider-specific wire errors are mapped to canonical errors in the lifecycle status rules (see [Lifecycle](lifecycle.md)). Retryable OTP errors never trip the route circuit breaker; terminal declines and gateway faults do.
