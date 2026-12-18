<!-- GENERATED FILE. Source: provider-contracts/numo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Testing & chaos — Numo Pay

The provider is deterministic and exposes test accounts, scenario presets, magic inputs and the ten chaos fault modes. Test fixtures are namespaced by execution plane and simulated merchant; resetting or mutating sandbox state can never touch Live state.

## Collection modes

| Mode | Description | Customer action |
| :--- | :--- | :--- |
| `PUSH_APPROVAL` | Provider sends a push notification/wallet approval request to the payer's device. | Tap approve/decline in the wallet app (simulated in the tester portal). |
| `QR_DISPLAY` | Checkout shows an EMVCo-style QR payload for the payer's bank/wallet app. | Scan the QR code with a wallet/bank app. |
| `OTP_PULL` | Provider sends an SMS OTP; the payer enters it on the checkout page. | Read the OTP on the registered phone and submit it. |
| `DEEP_LINK` | Checkout exposes a wallet deep link that opens the provider app with the payment prefilled. | Tap the deep link to open the wallet app. |
| `HYBRID` | One provider supports several concrete methods; the payer picks the sub-mode. | Choose OTP, QR, pay-code, push or deep-link method and complete it. |

## Test account conventions

```json
{
  "instrumentType": "CARD",
  "secretPin": "123",
  "expiry": "12/28",
  "currency": "LYD",
  "staticOtp": null,
  "defaultOtp": "123456",
  "otpLength": 6,
  "dailySpentResetTimezone": "Africa/Tripoli",
  "merchantScopedCopies": true,
  "personaCount": 5,
  "accountStatuses": [
    "ACTIVE",
    "FROZEN"
  ],
  "notes": "Seeded global personas plus merchant-owned copies; resets/deletes are plane- and merchant-scoped."
}
```

### Seeded personas

| # | Kind | Holder | Identifier | Status | Available (LYD) | Daily limit | Daily spent | Static OTP | Preset fault | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | rich | Numo Pay — High-Balance Test Account | `628000160000001` | ACTIVE | 50000.0000 | 25000.0000 | 0.0000 | — | — | Default rich test account; succeeds for normal amounts. |
| 2 | standard | Numo Pay — Standard Test Account | `628000160000002` | ACTIVE | 1500.0000 | 2000.0000 | 0.0000 | — | — | Standard retail balance (1,500 LYD). |
| 3 | low_balance | Numo Pay — Low Balance Account | `628000160000005` | ACTIVE | 5.0000 | 2000.0000 | 0.0000 | — | — | Fails with INSUFFICIENT_FUNDS above 5 LYD. |
| 4 | near_limit | Numo Pay — Near Daily Limit | `628000160000061` | ACTIVE | 5000.0000 | 50.0000 | 45.0000 | — | — | Only 5 LYD left on the daily limit -> LIMIT_EXCEEDED. |
| 5 | frozen | Numo Pay — Frozen Test Account | `628000160000999` | FROZEN | 10000.0000 | 5000.0000 | 0.0000 | — | TERMINAL_DECLINE_INSUFFICIENT_FUNDS | FROZEN status declines immediately at INITIATE. |

## Scenario presets

| Preset | Name | Description | Failure chance % | Behaviour |
| :--- | :--- | :--- | :--- | :--- |
| `healthy` | Healthy baseline | Default scenario: no scripted failure, 20–120 ms latency, magic inputs active. | 0 | Normal provider behaviour with magic inputs enabled. |
| `clean` | Clean | No scripted failure, zero latency and magic inputs bypassed. | 0 | Deterministic fast success; magic inputs are ignored. |
| `flaky` | Flaky | 25% overall failure chance distributed over phases and failure-mode weights. | 25 | Intermittent provider failures for resilience tests. |
| `timeout_on_confirm` | Timeout on confirm | 100% failure chance pinned to SUBMIT with TIMEOUT_HANG_ABOVE_STEP_TTL. | 100 | Submit hangs above step TTL and resolves as 504/UNKNOWN. |
| `outage` | Outage | Rail disabled: every request returns a gateway outage error. | 100 | 503/provider outage. |

## Magic inputs

| Input | Input type | Effect | Phase | Description |
| :--- | :--- | :--- | :--- | :--- |
| `000000` | otp | WRONG_OTP_RETRYABLE | SUBMIT | Magic OTP 000000 -> retryable wrong OTP. |
| `0000` | otp | WRONG_OTP_RETRYABLE | SUBMIT | Magic OTP 0000 -> retryable wrong OTP. |
| `999999` | otp | TERMINAL_DECLINE_INSUFFICIENT_FUNDS | SUBMIT | Magic OTP 999999 -> terminal decline (insufficient funds). |
| `500500` | otp | HTTP_500_GATEWAY_FAULT | SUBMIT | Magic OTP 500500 -> HTTP 500 gateway fault. |
| `408408` | otp | TIMEOUT_HANG_ABOVE_STEP_TTL | SUBMIT | Magic input 408408 -> simulated timeout hang for the configured hang window (HTTP 504 on completion). |
| `9901` | phone_suffix | TERMINAL_DECLINE_INSUFFICIENT_FUNDS | SUBMIT | Phone ending 9901 -> terminal decline (insufficient funds). |
| `9902` | phone_suffix | LIMIT_EXCEEDED_CUSTOMER_CEILING | SUBMIT | Phone ending 9902 -> customer ceiling/limit exceeded. |
| `9905` | phone_suffix | HTTP_500_GATEWAY_FAULT | SUBMIT | Phone ending 9905 -> HTTP 500 gateway fault. |
| `9906` | phone_suffix | TIMEOUT_HANG_ABOVE_STEP_TTL | SUBMIT | Magic input 9906 -> simulated timeout hang for the configured hang window (HTTP 504 on completion). |
| `9907` | phone_suffix | MALFORMED_OR_UNMAPPED_200_BODY | SUBMIT | Phone ending 9907 -> malformed/unmapped 200 body. |

## Chaos fault modes

| Mode | Phase | Description |
| :--- | :--- | :--- |
| `TERMINAL_DECLINE_INSUFFICIENT_FUNDS` | INITIATE/SUBMIT | HTTP 200 status FAILED with INSUFFICIENT_FUNDS (ActionCode 51). |
| `LIMIT_EXCEEDED_CUSTOMER_CEILING` | INITIATE/SUBMIT | HTTP 200 status FAILED with LIMIT_EXCEEDED. |
| `WRONG_OTP_RETRYABLE` | SUBMIT | HTTP 200 AWAITING_CUSTOMER with WRONG_OTP; retryable while attempts remain. |
| `HTTP_500_GATEWAY_FAULT` | any | HTTP 500 (or 503 for outage source) gateway fault. |
| `TIMEOUT_HANG_ABOVE_STEP_TTL` | any | Hangs for the configured timeout_hang_ms window (default 20 s) then returns HTTP 504 gateway timeout; the injected outcome is UNKNOWN if the caller times out first. |
| `SOCKET_RESET_MID_STREAM` | any | Aborts the TCP connection mid-stream (no HTTP response; 499 in-process marker). |
| `MALFORMED_OR_UNMAPPED_200_BODY` | any | HTTP 200 malformed/unmapped body so the caller cannot trust the response. |
| `RATE_LIMIT_HTTP_429` | any | HTTP 429 rate limited. |
| `AMOUNT_ROUNDING_MISMATCH` | SUBMIT | Settled amount differs from requested by +0.0500 LYD. |
| `CONFLICTING_WEBHOOK_VS_INQUIRY` | SUBMIT/VERIFY | PAID webhook while inquiry overrides status to FAILED. |

## Example execution flow

1. Obtain a credential from the control plane and call `GET /credential/check`.
2. Call the `initiate` endpoint with a seeded persona identifier and inspect the client action (OTP form, redirect, embedded session, QR, deep link, push approval or pay code).
3. Complete the `submit` / `verify` steps, then inspect the emitted webhook and statement.
4. Use `refund` or `reversal` to exercise cumulative caps and clearing movements.

Request/response examples for every lifecycle step are in [Examples](examples.md); OpenAPI schemas are in [openapi.json](openapi.json).
