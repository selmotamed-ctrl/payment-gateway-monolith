<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Lifecycle & state machine — CBL LYPay

The emulator implements one central payment state machine. Every transition is guarded atomically with idempotency, hold/capture/refund ledger operations and outbox webhook enqueue. Invalid predecessors or unknown references return `409 INVALID_STATE` / `404 NOT_FOUND` with no side effects.

## Canonical states

- **States:** `INITIATED`, `AWAITING_CUSTOMER`, `AUTHORIZED`, `CAPTURED`, `PARTIALLY_REFUNDED`, `REFUNDED`, `DISPUTED`, `CHARGEBACK_REVERSED`, `DECLINED`, `CANCELLED`, `VOIDED`, `EXPIRED`
- **Initial state:** `INITIATED`
- **Terminal states:** `DECLINED`, `CANCELLED`, `VOIDED`, `REFUNDED`, `CHARGEBACK_REVERSED`, `EXPIRED`

```mermaid
stateDiagram-v2
    [*] --> INITIATED
    INITIATED --> AWAITING_CUSTOMER: INITIATE (challenge issued (OTP sent, redirect, QR, push, pay code, deep link or hosted session))
    INITIATED --> AUTHORIZED: INITIATE (immediate authorization (integrated host capture))
    INITIATED --> DECLINED: INITIATE (declined, invalid account or validation failure)
    AWAITING_CUSTOMER --> AUTHORIZED: SUBMIT (valid OTP/evidence/approval; holds captured when configured)
    AWAITING_CUSTOMER --> AWAITING_CUSTOMER: SUBMIT (retryable OTP error while attempts remain)
    AWAITING_CUSTOMER --> DECLINED: SUBMIT (wrong OTP exhausted, limit exceeded, insufficient funds or terminal decline)
    AWAITING_CUSTOMER --> CANCELLED: CANCEL (cancel requested or challenge expired/abandoned)
    AUTHORIZED --> CAPTURED: CAPTURE (explicit capture or integrated capture on SUBMIT; amount <= held/authorized)
    AUTHORIZED --> VOIDED: VOID (void/cancel before capture)
    AUTHORIZED --> EXPIRED: AUTHORIZATION_EXPIRED (authorization window elapsed)
    CAPTURED --> PARTIALLY_REFUNDED: REFUND (partial amount less than remaining captured amount)
    PARTIALLY_REFUNDED --> REFUNDED: REFUND (remaining captured amount refunded)
    CAPTURED --> REFUNDED: REFUND (full refund of captured amount)
    PARTIALLY_REFUNDED --> PARTIALLY_REFUNDED: REFUND (additional partial refund while remaining captured amount stays positive)
    CAPTURED --> DISPUTED: DISPUTE (chargeback/dispute opened by provider or operator)
    DISPUTED --> CHARGEBACK_REVERSED: DISPUTE_WON_OR_REVERSED (dispute won/reversed; reserve released)
    DECLINED --> [*]
    CANCELLED --> [*]
    VOIDED --> [*]
    REFUNDED --> [*]
    CHARGEBACK_REVERSED --> [*]
    EXPIRED --> [*]
```

## Transitions

| From | To | Trigger | Guard / notes |
| :--- | :--- | :--- | :--- |
| `INITIATED` | `AWAITING_CUSTOMER` | INITIATE | challenge issued (OTP sent, redirect, QR, push, pay code, deep link or hosted session) |
| `INITIATED` | `AUTHORIZED` | INITIATE | immediate authorization (integrated host capture) |
| `INITIATED` | `DECLINED` | INITIATE | declined, invalid account or validation failure |
| `AWAITING_CUSTOMER` | `AUTHORIZED` | SUBMIT | valid OTP/evidence/approval; holds captured when configured |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` | SUBMIT | retryable OTP error while attempts remain |
| `AWAITING_CUSTOMER` | `DECLINED` | SUBMIT | wrong OTP exhausted, limit exceeded, insufficient funds or terminal decline |
| `AWAITING_CUSTOMER` | `CANCELLED` | CANCEL | cancel requested or challenge expired/abandoned |
| `AUTHORIZED` | `CAPTURED` | CAPTURE | explicit capture or integrated capture on SUBMIT; amount <= held/authorized |
| `AUTHORIZED` | `VOIDED` | VOID | void/cancel before capture |
| `AUTHORIZED` | `EXPIRED` | AUTHORIZATION_EXPIRED | authorization window elapsed |
| `CAPTURED` | `PARTIALLY_REFUNDED` | REFUND | partial amount less than remaining captured amount |
| `PARTIALLY_REFUNDED` | `REFUNDED` | REFUND | remaining captured amount refunded |
| `CAPTURED` | `REFUNDED` | REFUND | full refund of captured amount |
| `PARTIALLY_REFUNDED` | `PARTIALLY_REFUNDED` | REFUND | additional partial refund while remaining captured amount stays positive |
| `CAPTURED` | `DISPUTED` | DISPUTE | chargeback/dispute opened by provider or operator |
| `DISPUTED` | `CHARGEBACK_REVERSED` | DISPUTE_WON_OR_REVERSED | dispute won/reversed; reserve released |

## Wire status mapping

Provider wire labels map to canonical lifecycle states; the exact wire labels are also listed in each endpoint's status map.

| Wire status | Canonical state |
| :--- | :--- |
| `INITIATED` | `INITIATED` |
| `AWAITING_ACTION` | `AWAITING_CUSTOMER` |
| `AWAITING_CUSTOMER` | `AWAITING_CUSTOMER` |
| `PENDING` | `AWAITING_CUSTOMER` |
| `REQUESTED` | `AWAITING_CUSTOMER` |
| `OTP_SENT` | `AWAITING_CUSTOMER` |
| `CREATED` | `AWAITING_CUSTOMER` |
| `PROCESSING` | `AWAITING_CUSTOMER` |
| `VERIFYING` | `AWAITING_CUSTOMER` |
| `INVALID_OTP` | `AWAITING_CUSTOMER` |
| `WRONG_OTP` | `AWAITING_CUSTOMER` |
| `AUTHORIZED` | `AUTHORIZED` |
| `PAID` | `CAPTURED` |
| `SUCCEEDED` | `CAPTURED` |
| `SUCCESS` | `CAPTURED` |
| `CAPTURED` | `CAPTURED` |
| `Confirmed` | `CAPTURED` |
| `FAILED` | `DECLINED` |
| `DECLINED` | `DECLINED` |
| `FAILURE` | `DECLINED` |
| `Failed` | `DECLINED` |
| `Declined` | `DECLINED` |
| `REFUNDED` | `REFUNDED` |
| `PARTIALLY_REFUNDED` | `PARTIALLY_REFUNDED` |
| `REVERSED` | `CHARGEBACK_REVERSED` |
| `CANCELLED` | `CANCELLED` |
| `VOIDED` | `VOIDED` |
| `EXPIRED` | `EXPIRED` |
| `DISPUTED` | `DISPUTED` |
| `RELEASED` | `DECLINED` |
| `APPROVED` | `CAPTURED` |
| `Processing` | `AWAITING_CUSTOMER` |

## Blueprint status rules

| Phase | Selector | Op | Wire value | Attempt status | Canonical error | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| SUBMIT | status | EQUALS | "Confirmed" | SUCCEEDED | — | SUCCEEDED |
| SUBMIT | status | EQUALS | "Processing" | VERIFYING | — | VERIFYING |
| SUBMIT | status | EQUALS | "Declined" | FAILED | TERMINAL_DECLINE | FAILED |
| VERIFY | status | EQUALS | "Confirmed" | SUCCEEDED | — | SUCCEEDED |
| VERIFY | status | EQUALS | "Declined" | FAILED | TERMINAL_DECLINE | FAILED |

## Holds and capture

```json
{
  "enabled": true,
  "holdOnInitiate": true,
  "captureAmountRule": "capture amount <= remaining held/authorized amount",
  "captureStatuses": [
    "PAID",
    "SUCCEEDED",
    "CAPTURED"
  ],
  "releaseOn": [
    "FAILED",
    "CANCELLED",
    "DECLINED",
    "VOIDED",
    "EXPIRED"
  ],
  "allowCaptureWhenHoldNotActive": false,
  "atomicWithTransaction": true
}
```

## Refunds and reversals

```json
{
  "fullRefund": true,
  "partialRefund": true,
  "cumulativeCap": "captured_amount",
  "rejectsAboveCaptured": true,
  "reversesCommission": true,
  "reversalCreatesChargebackLedger": true,
  "allowedFromStates": [
    "CAPTURED",
    "PARTIALLY_REFUNDED",
    "DISPUTED"
  ]
}
```
