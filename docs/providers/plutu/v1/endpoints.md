<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Endpoints — Plutu

Base paths for this provider:

- Legacy/emulator base path: `/rails/plutu`
- Versioned provider base path: `/providers/plutu/v1`

All endpoint paths below are relative to the provider base path. Paths use {parameter} templates; examples substitute a concrete demo value.

## Operation coverage

| Operation | Phase | Supported | Mode | Endpoint ids |
| :--- | :--- | :--- | :--- | :--- |
| `credential_check` | CREDENTIAL_CHECK | Yes | credential_endpoint | `credential_check` |
| `pre_initiate` | PRE_INITIATE | Yes | validation_endpoint | `pre_initiate` |
| `initiate` | INITIATE | Yes | provider_submode_endpoints | `initiate_edfali`, `initiate_sadad`, `initiate_redirect` |
| `submit` | SUBMIT | Yes | provider_submode_endpoints | `submit_edfali`, `submit_sadad` |
| `verify` | VERIFY | Yes | status_inquiry | `verify` |
| `cancel` | CANCEL | Yes | cancel_endpoint | `cancel` |
| `void` | VOID | Yes | void_endpoint | `void` |
| `capture` | CAPTURE | Yes | explicit_capture_endpoint_with_implicit_on_confirm | `capture` |
| `refund_full` | REFUND | Yes | refund_endpoint_full_amount | `refund` |
| `refund_partial` | REFUND | Yes | refund_endpoint_partial_amount | `refund` |
| `reversal` | REFUND | Yes | reversal_endpoint | `reversal` |
| `settlement` | SETTLEMENT_FETCH | Yes | statement_fetch | `statement` |

## Endpoint catalogue

### initiate_edfali — `POST /edfali/verify`

Initiate via Plutu's Edfali OTP route. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `initiate_edfali` |
| Operation | `initiate` |
| Related operations | — |
| Phase | INITIATE |
| Sub-mode | `OTP_PULL` |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json`, `multipart/form-data` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. Must match the reference format. | — |
| `amount` | string | Yes | Amount in LYD wire format (STRING_DECIMAL, scale 100, precision 2). | — |
| `currency` | string | No | ISO 4217 currency code. | enum: `LYD`; default: `"LYD"` |
| `customer_mobile` | PHONE | No | Customer mobile number (Libyan local 09 format). | format: `09XXXXXXXX`; pattern: `"^09[0-9]{8}$"` |
| `mobile_number` | PHONE | No | Customer mobile number (Libyan local 09 format). | format: `09XXXXXXXX`; pattern: `"^09[0-9]{8}$"` |
| `return_url` | string | No | Browser return URL after redirect/hosted flow. | format: `uri` |
| `cancel_url` | string | No | Browser cancel URL after hosted flow. | format: `uri` |
| `webhook_url` | string | No | Allowlisted callback URL; defaults to the bound core inbound channel. | format: `uri` |

**Request example**

```json
{
  "method": "POST",
  "path": "/edfali/verify",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "customer_mobile": "0910000001",
    "mobile_number": "0910000001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "webhook_url": "https://merchant.example/webhooks/payments"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `our_reference` | string | Yes | Platform attempt reference. | — |
| `provider_reference` | string | Yes | Provider-issued payment reference. | — |
| `transaction_id` | string | Yes | Provider transaction identifier. | — |
| `status` | string | Yes | Provider wire status. | — |
| `amount` | string | Yes | Normalized amount in LYD (4 decimals). | — |
| `currency` | string | Yes | ISO 4217 currency. | — |
| `env` | string | Yes | Execution plane of the payment. | enum: `LIVE`, `SANDBOX` |
| `environment` | string | Yes | Alias of env. | enum: `LIVE`, `SANDBOX` |
| `expires_in_seconds` | integer | Yes | Seconds until the challenge/session expires. | — |
| `expires_at` | string | Yes | Absolute challenge/session expiry. | format: `date-time` |
| `otp_length` | integer | Yes | OTP digit length. | — |
| `masked_customer` | string | Yes | Masked payer identifier. | — |
| `otp` | string | No | Emulator test-mode OTP reveal for automated tests and the tester portal (optional). | — |
| `expected_otp` | string | No | Alias of otp for automated tests (optional). | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
  "status": "AWAITING_CUSTOMER",
  "amount": "10.5000",
  "currency": "LYD",
  "env": "SANDBOX",
  "environment": "SANDBOX",
  "expires_in_seconds": 900,
  "expires_at": "2026-12-17T00:15:00.000Z",
  "otp_length": 6,
  "masked_customer": "******0001"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `INITIATED` | `INITIATED` |
| `AWAITING_ACTION` | `AWAITING_CUSTOMER` |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` |
| `OTP_SENT` | `AWAITING_CUSTOMER` |
| `REQUESTED` | `AWAITING_CUSTOMER` |
| `CREATED` | `AWAITING_CUSTOMER` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `PAID` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `DECLINED` | `DECLINED` |
| `FAILED` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `AMOUNT_INVALID` | 400 | No | VALIDATION | Amount is malformed, out of range or does not match the provider amount profile. |
| `UNSUPPORTED_CURRENCY` | 400 | No | VALIDATION | Currency is not supported by this provider contract. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `FORBIDDEN_CREDENTIAL` | 403 | No | AUTHORIZATION | Credential is valid but lacks the required scope, or is bound to another plane/merchant. |
| `INSUFFICIENT_FUNDS` | 200 | No | TERMINAL_DECLINE | Simulated customer account has insufficient funds. |
| `LIMIT_EXCEEDED` | 200 | No | LIMIT_EXCEEDED | Simulated customer daily limit exceeded. |
| `ACCOUNT_FROZEN` | 200 | No | TERMINAL_DECLINE | Simulated customer account is frozen. |
| `ACCOUNT_EXPIRED` | 200 | No | TERMINAL_DECLINE | Simulated customer account/instrument is expired. |
| `ACCOUNT_BLOCKED` | 200 | No | TERMINAL_DECLINE | Simulated customer account is blocked. |
| `WEBHOOK_URL_NOT_ALLOWED` | 400 | No | VALIDATION | Webhook URL host is not on the allowed delivery list. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### submit_edfali — `POST /edfali/confirm`

Confirm the Edfali OTP payment. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `submit_edfali` |
| Operation | `submit` |
| Related operations | — |
| Phase | SUBMIT |
| Sub-mode | `OTP_PULL` |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json`, `multipart/form-data` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `otp` | OTP | No | OTP code (required for OTP_PULL submit; 6 digits). | sensitive (never log); pattern: `"^[0-9]{6}$"` |
| `evidence` | string | No | Signed return/callback evidence or server-side confirmation token. | — |
| `action` | string | No | Hosted/push approval action when applicable. | enum: `APPROVE`, `DECLINE` |

**Request example**

```json
{
  "method": "POST",
  "path": "/edfali/confirm",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "otp": "123456",
    "evidence": "signed-return-evidence",
    "action": "APPROVE"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `our_reference` | string | Yes | Platform attempt reference. | — |
| `provider_reference` | string | Yes | Provider-issued payment reference. | — |
| `transaction_id` | string | Yes | Provider transaction identifier. | — |
| `status` | string | Yes | Provider wire status. | — |
| `success` | boolean | Yes | True when the provider accepted the payment. | — |
| `amount` | string | Yes | Normalized requested amount (LYD, 4 decimals). | — |
| `settled_amount` | string | Yes | Settled amount (LYD, 4 decimals). | — |
| `currency` | string | Yes | ISO 4217 currency. | — |
| `env` | string | Yes | Execution plane. | enum: `LIVE`, `SANDBOX` |
| `environment` | string | Yes | Alias of env. | enum: `LIVE`, `SANDBOX` |
| `bank_reference` | string | No | Provider bank/network reference when returned. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
  "status": "PAID",
  "success": true,
  "amount": "10.5000",
  "settled_amount": "10.5000",
  "currency": "LYD",
  "env": "SANDBOX",
  "environment": "SANDBOX",
  "bank_reference": "FK-PLUTU-DEMO-0001"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `PAID` | `CAPTURED` |
| `SUCCEEDED` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `CAPTURED` | `CAPTURED` |
| `Confirmed` | `CAPTURED` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `Processing` | `AWAITING_CUSTOMER` |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` |
| `INVALID_OTP` | `AWAITING_CUSTOMER` |
| `WRONG_OTP` | `AWAITING_CUSTOMER` |
| `FAILED` | `DECLINED` |
| `DECLINED` | `DECLINED` |
| `FAILURE` | `DECLINED` |
| `Failed` | `DECLINED` |
| `Declined` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `INVALID_OTP` | 200 | Yes | RETRYABLE_OTP | The OTP is incorrect; the attempt returns to AWAITING_CUSTOMER while attempts remain. |
| `WRONG_OTP` | 200 | Yes | RETRYABLE_OTP | Alias code for an incorrect OTP. |
| `OTP_ATTEMPTS_EXCEEDED` | 409 | No | TERMINAL_DECLINE | Maximum OTP attempts reached; the payment is declined. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |
| `OTP_REQUIRED` | 400 | No | VALIDATION | An OTP is required to confirm this OTP-pull or hybrid transaction. |

### initiate_sadad — `POST /sadad/verify`

Initiate via Plutu's Sadad OTP route. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `initiate_sadad` |
| Operation | `initiate` |
| Related operations | — |
| Phase | INITIATE |
| Sub-mode | `OTP_PULL` |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json`, `multipart/form-data` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. Must match the reference format. | — |
| `amount` | string | Yes | Amount in LYD wire format (STRING_DECIMAL, scale 100, precision 2). | — |
| `currency` | string | No | ISO 4217 currency code. | enum: `LYD`; default: `"LYD"` |
| `customer_mobile` | PHONE | No | Customer mobile number (Libyan local 09 format). | format: `09XXXXXXXX`; pattern: `"^09[0-9]{8}$"` |
| `mobile_number` | PHONE | No | Customer mobile number (Libyan local 09 format). | format: `09XXXXXXXX`; pattern: `"^09[0-9]{8}$"` |
| `return_url` | string | No | Browser return URL after redirect/hosted flow. | format: `uri` |
| `cancel_url` | string | No | Browser cancel URL after hosted flow. | format: `uri` |
| `webhook_url` | string | No | Allowlisted callback URL; defaults to the bound core inbound channel. | format: `uri` |

**Request example**

```json
{
  "method": "POST",
  "path": "/sadad/verify",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "customer_mobile": "0910000001",
    "mobile_number": "0910000001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "webhook_url": "https://merchant.example/webhooks/payments"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `our_reference` | string | Yes | Platform attempt reference. | — |
| `provider_reference` | string | Yes | Provider-issued payment reference. | — |
| `transaction_id` | string | Yes | Provider transaction identifier. | — |
| `status` | string | Yes | Provider wire status. | — |
| `amount` | string | Yes | Normalized amount in LYD (4 decimals). | — |
| `currency` | string | Yes | ISO 4217 currency. | — |
| `env` | string | Yes | Execution plane of the payment. | enum: `LIVE`, `SANDBOX` |
| `environment` | string | Yes | Alias of env. | enum: `LIVE`, `SANDBOX` |
| `expires_in_seconds` | integer | Yes | Seconds until the challenge/session expires. | — |
| `expires_at` | string | Yes | Absolute challenge/session expiry. | format: `date-time` |
| `otp_length` | integer | Yes | OTP digit length. | — |
| `masked_customer` | string | Yes | Masked payer identifier. | — |
| `otp` | string | No | Emulator test-mode OTP reveal for automated tests and the tester portal (optional). | — |
| `expected_otp` | string | No | Alias of otp for automated tests (optional). | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
  "status": "AWAITING_CUSTOMER",
  "amount": "10.5000",
  "currency": "LYD",
  "env": "SANDBOX",
  "environment": "SANDBOX",
  "expires_in_seconds": 900,
  "expires_at": "2026-12-17T00:15:00.000Z",
  "otp_length": 6,
  "masked_customer": "******0001"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `INITIATED` | `INITIATED` |
| `AWAITING_ACTION` | `AWAITING_CUSTOMER` |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` |
| `OTP_SENT` | `AWAITING_CUSTOMER` |
| `REQUESTED` | `AWAITING_CUSTOMER` |
| `CREATED` | `AWAITING_CUSTOMER` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `PAID` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `DECLINED` | `DECLINED` |
| `FAILED` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `AMOUNT_INVALID` | 400 | No | VALIDATION | Amount is malformed, out of range or does not match the provider amount profile. |
| `UNSUPPORTED_CURRENCY` | 400 | No | VALIDATION | Currency is not supported by this provider contract. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `FORBIDDEN_CREDENTIAL` | 403 | No | AUTHORIZATION | Credential is valid but lacks the required scope, or is bound to another plane/merchant. |
| `INSUFFICIENT_FUNDS` | 200 | No | TERMINAL_DECLINE | Simulated customer account has insufficient funds. |
| `LIMIT_EXCEEDED` | 200 | No | LIMIT_EXCEEDED | Simulated customer daily limit exceeded. |
| `ACCOUNT_FROZEN` | 200 | No | TERMINAL_DECLINE | Simulated customer account is frozen. |
| `ACCOUNT_EXPIRED` | 200 | No | TERMINAL_DECLINE | Simulated customer account/instrument is expired. |
| `ACCOUNT_BLOCKED` | 200 | No | TERMINAL_DECLINE | Simulated customer account is blocked. |
| `WEBHOOK_URL_NOT_ALLOWED` | 400 | No | VALIDATION | Webhook URL host is not on the allowed delivery list. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### submit_sadad — `POST /sadad/confirm`

Confirm the Sadad OTP payment. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `submit_sadad` |
| Operation | `submit` |
| Related operations | — |
| Phase | SUBMIT |
| Sub-mode | `OTP_PULL` |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json`, `multipart/form-data` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `otp` | OTP | No | OTP code (required for OTP_PULL submit; 6 digits). | sensitive (never log); pattern: `"^[0-9]{6}$"` |
| `evidence` | string | No | Signed return/callback evidence or server-side confirmation token. | — |
| `action` | string | No | Hosted/push approval action when applicable. | enum: `APPROVE`, `DECLINE` |

**Request example**

```json
{
  "method": "POST",
  "path": "/sadad/confirm",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "otp": "123456",
    "evidence": "signed-return-evidence",
    "action": "APPROVE"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `our_reference` | string | Yes | Platform attempt reference. | — |
| `provider_reference` | string | Yes | Provider-issued payment reference. | — |
| `transaction_id` | string | Yes | Provider transaction identifier. | — |
| `status` | string | Yes | Provider wire status. | — |
| `success` | boolean | Yes | True when the provider accepted the payment. | — |
| `amount` | string | Yes | Normalized requested amount (LYD, 4 decimals). | — |
| `settled_amount` | string | Yes | Settled amount (LYD, 4 decimals). | — |
| `currency` | string | Yes | ISO 4217 currency. | — |
| `env` | string | Yes | Execution plane. | enum: `LIVE`, `SANDBOX` |
| `environment` | string | Yes | Alias of env. | enum: `LIVE`, `SANDBOX` |
| `bank_reference` | string | No | Provider bank/network reference when returned. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
  "status": "PAID",
  "success": true,
  "amount": "10.5000",
  "settled_amount": "10.5000",
  "currency": "LYD",
  "env": "SANDBOX",
  "environment": "SANDBOX",
  "bank_reference": "FK-PLUTU-DEMO-0001"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `PAID` | `CAPTURED` |
| `SUCCEEDED` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `CAPTURED` | `CAPTURED` |
| `Confirmed` | `CAPTURED` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `Processing` | `AWAITING_CUSTOMER` |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` |
| `INVALID_OTP` | `AWAITING_CUSTOMER` |
| `WRONG_OTP` | `AWAITING_CUSTOMER` |
| `FAILED` | `DECLINED` |
| `DECLINED` | `DECLINED` |
| `FAILURE` | `DECLINED` |
| `Failed` | `DECLINED` |
| `Declined` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `INVALID_OTP` | 200 | Yes | RETRYABLE_OTP | The OTP is incorrect; the attempt returns to AWAITING_CUSTOMER while attempts remain. |
| `WRONG_OTP` | 200 | Yes | RETRYABLE_OTP | Alias code for an incorrect OTP. |
| `OTP_ATTEMPTS_EXCEEDED` | 409 | No | TERMINAL_DECLINE | Maximum OTP attempts reached; the payment is declined. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |
| `OTP_REQUIRED` | 400 | No | VALIDATION | An OTP is required to confirm this OTP-pull or hybrid transaction. |

### initiate_redirect — `POST /tlync/create`

Initiate via Plutu's hosted redirect route. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `initiate_redirect` |
| Operation | `initiate` |
| Related operations | — |
| Phase | INITIATE |
| Sub-mode | `REDIRECT` |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json`, `multipart/form-data` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. Must match the reference format. | — |
| `amount` | string | Yes | Amount in LYD wire format (STRING_DECIMAL, scale 100, precision 2). | — |
| `currency` | string | No | ISO 4217 currency code. | enum: `LYD`; default: `"LYD"` |
| `customer_mobile` | PHONE | No | Customer mobile number (Libyan local 09 format). | format: `09XXXXXXXX`; pattern: `"^09[0-9]{8}$"` |
| `mobile_number` | PHONE | No | Customer mobile number (Libyan local 09 format). | format: `09XXXXXXXX`; pattern: `"^09[0-9]{8}$"` |
| `return_url` | string | No | Browser return URL after redirect/hosted flow. | format: `uri` |
| `cancel_url` | string | No | Browser cancel URL after hosted flow. | format: `uri` |
| `webhook_url` | string | No | Allowlisted callback URL; defaults to the bound core inbound channel. | format: `uri` |

**Request example**

```json
{
  "method": "POST",
  "path": "/tlync/create",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "customer_mobile": "0910000001",
    "mobile_number": "0910000001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "webhook_url": "https://merchant.example/webhooks/payments"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `our_reference` | string | Yes | Platform attempt reference. | — |
| `provider_reference` | string | Yes | Provider-issued payment reference. | — |
| `transaction_id` | string | Yes | Provider transaction identifier. | — |
| `status` | string | Yes | Provider wire status. | — |
| `amount` | string | Yes | Normalized amount in LYD (4 decimals). | — |
| `currency` | string | Yes | ISO 4217 currency. | — |
| `env` | string | Yes | Execution plane of the payment. | enum: `LIVE`, `SANDBOX` |
| `environment` | string | Yes | Alias of env. | enum: `LIVE`, `SANDBOX` |
| `expires_in_seconds` | integer | Yes | Seconds until the challenge/session expires. | — |
| `expires_at` | string | Yes | Absolute challenge/session expiry. | format: `date-time` |
| `redirect_url` | string | Yes | Hosted checkout URL to redirect the payer to. | format: `uri` |
| `return_url` | string | No | Return URL echoed from the request. | format: `uri` |
| `cancel_url` | string | No | Cancel URL echoed from the request. | format: `uri` |
| `otp` | string | No | Emulator test-mode OTP reveal for automated tests and the tester portal (optional). | — |
| `expected_otp` | string | No | Alias of otp for automated tests (optional). | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
  "status": "AWAITING_CUSTOMER",
  "amount": "10.5000",
  "currency": "LYD",
  "env": "SANDBOX",
  "environment": "SANDBOX",
  "expires_in_seconds": 900,
  "expires_at": "2026-12-17T00:15:00.000Z",
  "redirect_url": "https://sandbox.fake-rails.example/rails/plutu/hosted/redirect/DEMO-001",
  "return_url": "https://merchant.example/return",
  "cancel_url": "https://merchant.example/cancel"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `INITIATED` | `INITIATED` |
| `AWAITING_ACTION` | `AWAITING_CUSTOMER` |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` |
| `OTP_SENT` | `AWAITING_CUSTOMER` |
| `REQUESTED` | `AWAITING_CUSTOMER` |
| `CREATED` | `AWAITING_CUSTOMER` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `PAID` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `DECLINED` | `DECLINED` |
| `FAILED` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `AMOUNT_INVALID` | 400 | No | VALIDATION | Amount is malformed, out of range or does not match the provider amount profile. |
| `UNSUPPORTED_CURRENCY` | 400 | No | VALIDATION | Currency is not supported by this provider contract. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `FORBIDDEN_CREDENTIAL` | 403 | No | AUTHORIZATION | Credential is valid but lacks the required scope, or is bound to another plane/merchant. |
| `INSUFFICIENT_FUNDS` | 200 | No | TERMINAL_DECLINE | Simulated customer account has insufficient funds. |
| `LIMIT_EXCEEDED` | 200 | No | LIMIT_EXCEEDED | Simulated customer daily limit exceeded. |
| `ACCOUNT_FROZEN` | 200 | No | TERMINAL_DECLINE | Simulated customer account is frozen. |
| `ACCOUNT_EXPIRED` | 200 | No | TERMINAL_DECLINE | Simulated customer account/instrument is expired. |
| `ACCOUNT_BLOCKED` | 200 | No | TERMINAL_DECLINE | Simulated customer account is blocked. |
| `WEBHOOK_URL_NOT_ALLOWED` | 400 | No | VALIDATION | Webhook URL host is not on the allowed delivery list. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### verify — `GET /status/{reference}`

Inquire payment status. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `verify` |
| Operation | `verify` |
| Related operations | — |
| Phase | VERIFY |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":false,"header":null,"reason":"Safe read-only request."} |
| Content types | `application/json` |

**Path parameters**

| Name | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Path parameter reference. |

**Request example**

```json
{
  "method": "GET",
  "path": "/status/REF-DEMO-001",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Accept": "application/json"
  },
  "query": {}
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `our_reference` | string | Yes | Platform attempt reference. | — |
| `provider_reference` | string | Yes | Provider-issued payment reference. | — |
| `transaction_id` | string | Yes | Provider transaction identifier. | — |
| `network_reference` | string | No | Network/switch reference when available. | — |
| `status` | string | Yes | Provider wire status. | — |
| `result` | string | Yes | Provider result label (SUCCESS/FAILED/PENDING). | — |
| `payment` | object | Yes | Nested provider payment projection. | — |
| `amount` | string | Yes | Normalized/settled amount (LYD, 4 decimals). | — |
| `currency` | string | Yes | ISO 4217 currency. | — |
| `env` | string | Yes | Execution plane. | enum: `LIVE`, `SANDBOX` |
| `environment` | string | Yes | Alias of env. | enum: `LIVE`, `SANDBOX` |
| `ActionCode` | string | No | Provider action/result code (00 = success where applicable). | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
  "network_reference": "NET-DEMO-0001",
  "status": "PAID",
  "result": "SUCCESS",
  "payment": {
    "status": "Captured"
  },
  "amount": "10.5000",
  "currency": "LYD",
  "env": "SANDBOX",
  "environment": "SANDBOX",
  "ActionCode": "00"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `PAID` | `CAPTURED` |
| `SUCCEEDED` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `CAPTURED` | `CAPTURED` |
| `Confirmed` | `CAPTURED` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `Processing` | `AWAITING_CUSTOMER` |
| `FAILED` | `DECLINED` |
| `DECLINED` | `DECLINED` |
| `FAILURE` | `DECLINED` |
| `Failed` | `DECLINED` |
| `Declined` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### credential_check — `GET /credential/check`

Verify the provider credential binding. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `credential_check` |
| Operation | `credential_check` |
| Related operations | — |
| Phase | CREDENTIAL_CHECK |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":false,"header":null,"reason":"Safe read-only request."} |
| Content types | `application/json` |

**Request example**

```json
{
  "method": "GET",
  "path": "/credential/check",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Accept": "application/json"
  },
  "query": {}
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `valid` | boolean | Yes | True when the credential is valid. | — |
| `provider` | string | Yes | Provider code. | — |
| `environment` | string | Yes | Provider environment (EMULATOR). | — |
| `credentialId` | string | Yes | Credential identifier. | — |
| `scopes` | array | Yes | Authorized scopes. | — |

**Response example**

```json
{
  "valid": true,
  "provider": "plutu",
  "environment": "EMULATOR",
  "credentialId": "cred-demo-001",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ]
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `VALID` | `AUTHORIZED` |
| `INVALID` | `DECLINED` |
| `UNAUTHORIZED` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `FORBIDDEN_CREDENTIAL` | 403 | No | AUTHORIZATION | Credential is valid but lacks the required scope, or is bound to another plane/merchant. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### pre_initiate — `POST /pre-initiate`

Validate eligibility, amount, reference and customer fields before initiation. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `pre_initiate` |
| Operation | `pre_initiate` |
| Related operations | — |
| Phase | PRE_INITIATE |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `amount` | string | Yes | Amount in wire format. | — |
| `currency` | string | No | ISO 4217 currency. | enum: `LYD`; default: `"LYD"` |
| `customer` | object | No | Optional customer details to validate. | — |

**Request example**

```json
{
  "method": "POST",
  "path": "/pre-initiate",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "customer": {}
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `valid` | boolean | Yes | Eligibility result. | — |
| `reference` | string | Yes | Merchant reference. | — |
| `amount` | string | Yes | Normalized wire amount. | — |
| `currency` | string | Yes | Currency. | — |
| `fee` | string | Yes | Estimated fee. | — |
| `eligible` | boolean | Yes | Eligible to initiate. | — |

**Response example**

```json
{
  "valid": true,
  "reference": "REF-DEMO-001",
  "amount": "10.50",
  "currency": "LYD",
  "fee": "0.1000",
  "eligible": true
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `VALID` | `AUTHORIZED` |
| `ELIGIBLE` | `AUTHORIZED` |
| `INELIGIBLE` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `AMOUNT_INVALID` | 400 | No | VALIDATION | Amount is malformed, out of range or does not match the provider amount profile. |
| `UNSUPPORTED_CURRENCY` | 400 | No | VALIDATION | Currency is not supported by this provider contract. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |

### cancel — `POST /cancel`

Cancel a pending/unpaid payment. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `cancel` |
| Operation | `cancel` |
| Related operations | — |
| Phase | CANCEL |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `reason` | string | No | Cancellation/void reason. | — |

**Request example**

```json
{
  "method": "POST",
  "path": "/cancel",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "reason": "customer_requested"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `provider_reference` | string | Yes | Provider payment reference. | — |
| `status` | string | Yes | CANCELLED or VOIDED. | — |
| `success` | boolean | Yes | Operation succeeded. | — |
| `amount` | string | No | Amount (LYD 4 dp). | — |
| `currency` | string | Yes | Currency. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "status": "CANCELLED",
  "success": true,
  "amount": "10.5000",
  "currency": "LYD"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `CANCELLED` | `CANCELLED` |
| `VOIDED` | `VOIDED` |
| `FAILED` | `DECLINED` |
| `PAID` | `CAPTURED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### void — `POST /void`

Void an authorized payment before settlement. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `void` |
| Operation | `void` |
| Related operations | — |
| Phase | VOID |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `reason` | string | No | Cancellation/void reason. | — |

**Request example**

```json
{
  "method": "POST",
  "path": "/void",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "reason": "customer_requested"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `provider_reference` | string | Yes | Provider payment reference. | — |
| `status` | string | Yes | CANCELLED or VOIDED. | — |
| `success` | boolean | Yes | Operation succeeded. | — |
| `amount` | string | No | Amount (LYD 4 dp). | — |
| `currency` | string | Yes | Currency. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "status": "VOIDED",
  "success": true,
  "amount": "10.5000",
  "currency": "LYD"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `CANCELLED` | `CANCELLED` |
| `VOIDED` | `VOIDED` |
| `FAILED` | `DECLINED` |
| `PAID` | `CAPTURED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### capture — `POST /capture`

Capture authorized/held funds explicitly (implicit on confirm for auto-capture rails). Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `capture` |
| Operation | `capture` |
| Related operations | — |
| Phase | CAPTURE |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference of the authorized payment. | — |
| `amount` | string | No | Optional capture amount <= remaining held amount. | — |

**Request example**

```json
{
  "method": "POST",
  "path": "/capture",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `provider_reference` | string | Yes | Provider payment reference. | — |
| `status` | string | Yes | CAPTURED. | — |
| `success` | boolean | Yes | Capture succeeded. | — |
| `amount` | string | Yes | Captured amount (LYD 4 dp). | — |
| `currency` | string | Yes | Currency. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "status": "CAPTURED",
  "success": true,
  "amount": "10.5000",
  "currency": "LYD"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `CAPTURED` | `CAPTURED` |
| `PAID` | `CAPTURED` |
| `ALREADY_CAPTURED` | `CAPTURED` |
| `FAILED` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `CAPTURE_EXCEEDS_AVAILABLE` | 409 | No | INVALID_STATE | Capture amount exceeds the remaining held/authorized amount. |
| `CAPTURE_HOLD_NOT_ACTIVE` | 409 | No | INVALID_STATE | The hold is released/expired/not open and cannot be captured. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |

### refund — `POST /refund`

Refund a captured payment in full or partially. Contract endpoint for Plutu.

| Property | Value |
| :--- | :--- |
| Endpoint id | `refund` |
| Operation | `refund_full` |
| Related operations | `refund_partial` |
| Phase | REFUND |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference of the captured payment. | — |
| `amount` | string | No | Partial refund amount in wire format (<= remaining captured); omit or equal total for full refund. | — |
| `reason` | string | No | Human-readable refund reason. | — |

**Request example**

```json
{
  "method": "POST",
  "path": "/refund",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "reason": "customer_requested"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `provider_reference` | string | Yes | Provider payment reference. | — |
| `provider_refund_ref` | string | Yes | Provider refund reference. | — |
| `status` | string | Yes | REFUNDED or PARTIALLY_REFUNDED. | — |
| `success` | boolean | Yes | Refund accepted. | — |
| `amount` | string | Yes | Refunded amount (LYD 4 dp). | — |
| `currency` | string | Yes | Currency. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "provider_refund_ref": "RF-FK-PLUTU-DEMO-0001",
  "status": "REFUNDED",
  "success": true,
  "amount": "10.5000",
  "currency": "LYD"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `REFUNDED` | `REFUNDED` |
| `PARTIALLY_REFUNDED` | `PARTIALLY_REFUNDED` |
| `FAILED` | `DECLINED` |
| `NOT_REFUNDABLE` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `NOT_REFUNDABLE` | 409 | No | INVALID_STATE | The payment is not captured/settled and cannot be refunded. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `REFUND_EXCEEDS_CAPTURED_AMOUNT` | 409 | No | INVALID_STATE | Cumulative refunds would exceed the captured amount. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### reversal — `POST /reversal`

Open an emulated dispute (action DISPUTE) or record/answer a reversal; amount limits a partial reversal.

| Property | Value |
| :--- | :--- |
| Endpoint id | `reversal` |
| Operation | `reversal` |
| Related operations | — |
| Phase | REFUND |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":true,"header":"Idempotency-Key","scope":"provider+endpoint+merchant+key","requestHash":"sha256(raw_body+content_type)","replay":"Returns the original status and body with Idempotent-Replayed: true.","conflictStatus":409,"ttlSeconds":86400} |
| Content types | `application/json` |

**Request schema**

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `amount` | string | No | Optional partial reversal amount; omit for full reversal. | — |
| `reason` | string | No | Reversal/chargeback reason. | — |

**Request example**

```json
{
  "method": "POST",
  "path": "/reversal",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "reason": "customer_requested"
  }
}
```

**Response — HTTP 200** (`application/json`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `reference` | string | Yes | Merchant/attempt reference. | — |
| `provider_reference` | string | Yes | Provider payment reference. | — |
| `status` | string | Yes | REVERSED. | — |
| `success` | boolean | Yes | Reversal succeeded. | — |
| `amount` | string | Yes | Reversed amount (LYD 4 dp). | — |
| `currency` | string | Yes | Currency. | — |

**Response example**

```json
{
  "reference": "REF-DEMO-001",
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "status": "REVERSED",
  "success": true,
  "amount": "10.5000",
  "currency": "LYD"
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `REVERSED` | `CHARGEBACK_REVERSED` |
| `FAILED` | `DECLINED` |
| `DISPUTED` | `DISPUTED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `UNKNOWN_REFERENCE` | 404 | No | NOT_FOUND | No payment exists for the supplied reference. |
| `INVALID_STATE` | 409 | No | INVALID_STATE | Operation is not valid for the payment's current lifecycle state. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `TIMEOUT` | 504 | Yes | GATEWAY_FAULT | Simulated upstream timeout/hang. |

### statement — `GET /statement`

Returns settled statement lines for Plutu as CSV (default), JSON or XLSX.

| Property | Value |
| :--- | :--- |
| Endpoint id | `statement` |
| Operation | `settlement` |
| Related operations | — |
| Phase | SETTLEMENT_FETCH |
| Sub-mode | — |
| Auth profile | `api_key` |
| Idempotency | {"supported":false,"header":null,"reason":"Safe read-only request."} |
| Content types | `text/csv`, `application/json`, `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet` |

**Query parameters**

| Name | Type | Required | Description | Enum |
| :--- | :--- | :--- | :--- | :--- |
| `from` | string | No | Inclusive window start. | — |
| `to` | string | No | Inclusive window end. | — |
| `format` | string | No | Statement format (default csv). | `csv`, `json`, `xlsx` |
| `cursor` | string | No | Keyset pagination cursor returned by a truncated response. | — |
| `limit` | integer | No | Page size (default 1000, maximum 100000). | — |

**Request example**

```json
{
  "method": "GET",
  "path": "/statement",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "Accept": "application/json"
  },
  "query": {
    "from": "2026-12-01T00:00:00.000Z",
    "to": "2026-12-17T00:00:00.000Z",
    "format": "csv"
  }
}
```

**Response — HTTP 200** (`text/csv`)

| Field | Type | Required | Description | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `gateway` | string | Yes | Provider gateway code. | — |
| `window_start` | string | Yes | Window start (RFC 3339). | — |
| `window_end` | string | Yes | Window end (RFC 3339). | — |
| `currency` | string | Yes | Statement currency or MIXED. | — |
| `execution_plane` | string | Yes | SANDBOX or LIVE. | — |
| `row_count` | integer | Yes | Lines returned in this page. | — |
| `total_count` | integer | Yes | Total matching lines in the window. | — |
| `truncated` | boolean | Yes | True when more lines remain; follow next_cursor. | — |
| `next_cursor` | string | No | Opaque cursor for the next page. | — |
| `checksum_sha256` | string | Yes | SHA-256 of the response artifact (also X-Statement-SHA256). | — |
| `lines` | array | Yes | Statement lines (provider_reference, our_reference, amount, fee, currency, status, settled_at). | — |

**Response example**

```json
{
  "gateway": "plutu",
  "window_start": "2026-01-01T00:00:00.000Z",
  "window_end": "2026-01-31T23:59:59.999Z",
  "currency": "LYD",
  "execution_plane": "SANDBOX",
  "row_count": 1,
  "total_count": 1,
  "truncated": false,
  "next_cursor": null,
  "checksum_sha256": "<sha256>",
  "lines": [
    {
      "provider_reference": "FK-DEMO-0001",
      "our_reference": "REF-DEMO-001",
      "amount": "10.5000",
      "fee": "0.1000",
      "currency": "LYD",
      "status": "PAID",
      "settled_at": "2026-01-15T10:00:00.000Z"
    }
  ]
}
```

**Wire status → canonical status**

| Wire status | Canonical lifecycle state |
| :--- | :--- |
| `SETTLED` | `CAPTURED` |
| `PAID` | `CAPTURED` |
| `REFUNDED` | `REFUNDED` |
| `UNMATCHED` | `DECLINED` |

**Error map**

| Error code | HTTP status | Retryable | Canonical error | Description |
| :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | No | VALIDATION | Request body, query or path validation failed. |
| `UNAUTHENTICATED` | 401 | No | AUTHENTICATION | Missing or invalid provider credential. |
| `RATE_LIMITED` | 429 | Yes | RATE_LIMITED | Provider or emulator rate limit exceeded. |
| `GATEWAY_FAULT` | 503 | Yes | GATEWAY_FAULT | Simulated upstream gateway fault/outage. |
| `INVALID_WINDOW` | 400 | No | VALIDATION | Statement from/to window is malformed or from is after to. |

## Hosted, redirect, embedded, QR, push, pay-code and SDK surfaces

### Hosted checkout

```json
{
  "supported": true,
  "actionToken": "single-use, transaction-bound, 15-minute TTL (hosted/simulated approval)",
  "hostedFramePath": "/hosted/widget-frame",
  "redirectPath": "/hosted/redirect/{transactionId}",
  "sessionTtlSeconds": 900,
  "returnUrlFields": [
    "return_url",
    "returnUrl",
    "callback_url"
  ],
  "cancelUrlFields": [
    "cancel_url",
    "cancelUrl"
  ]
}
```

### Redirect

```json
{
  "supported": true,
  "initiateEndpointId": "initiate",
  "sessionTtlSeconds": 900,
  "urlField": "redirect_url",
  "returnMethod": "GET",
  "returnUrlField": "return_url",
  "cancelUrlField": "cancel_url",
  "description": "Create a payment then redirect the payer's browser to redirect_url; the return/callback is treated as an untrusted hint and verified by inquiry/webhook."
}
```

### Embedded

```json
{
  "supported": false,
  "mode": "none",
  "initiateEndpointId": "initiate",
  "sessionIdField": "session_id",
  "widgetUrlField": "widget_url",
  "sdkScriptUrl": null,
  "description": "Embedded widget is not one of this provider's declared collection modes."
}
```

### QR display

```json
{
  "supported": false,
  "field": "qr_payload",
  "format": "EMVCo-style pipe-delimited payload: EMVCO|<provider>|<provider_reference>|<amount>|<currency>",
  "expiresAtField": "expires_at"
}
```

### Deep link

```json
{
  "supported": false,
  "field": "deep_link_url",
  "urlTemplate": "https://sandbox.fake-rails.example/rails/plutu/hosted/deep-link/{transactionId}"
}
```

### Push approval

```json
{
  "supported": false,
  "field": "approval_state",
  "approvalReferenceField": "push_reference",
  "callbackEvents": [
    "payment.paid",
    "payment.failed",
    "payment.cancelled"
  ],
  "instructions": "Payer taps approve/decline in the wallet app; the emulator simulates this through the hosted/tester portal action endpoint with a single-use action token."
}
```

### Pay code

```json
{
  "supported": false,
  "field": "pay_code",
  "length": 6,
  "currency": "LYD",
  "description": "Short numeric code displayed to the payer and entered in the wallet app/USSD."
}
```

### SDK

```json
{
  "supported": false,
  "version": "v1",
  "discoveryPath": "/sdk",
  "scriptUrl": null,
  "sri": "sha384-<base64 digest of the generated script>",
  "scripts": [],
  "description": "No browser SDK script is declared for this provider; integration is server API/hosted redirect only."
}
```
