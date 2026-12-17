<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Examples — GPay Libya

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

## Initiate payment

- **Kind:** Endpoint: `initiate`
- **Description:** Create a payment using the /request endpoint and inspect the client action fields.

**Request**

```json
{
  "method": "POST",
  "path": "/request",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "X-Timestamp": "1765939200",
    "X-Signature": "<hex-hmac-sha256>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "customer_mobile": "0910000001",
    "wallet_id": "WALLET-DEMO-001",
    "subMode": "OTP_PULL",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "webhook_url": "https://merchant.example/webhooks/payments"
  }
}
```

**Response**

```json
{
  "status": 200,
  "body": {
    "reference": "REF-DEMO-001",
    "our_reference": "REF-DEMO-001",
    "provider_reference": "FK-GPAY_LIBYA-DEMO-0001",
    "transaction_id": "FK-GPAY_LIBYA-DEMO-0001",
    "status": "AWAITING_CUSTOMER",
    "amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "expires_in_seconds": 900,
    "expires_at": "2026-12-17T00:15:00.000Z",
    "otp_length": 6,
    "masked_customer": "******0001",
    "qr_payload": "EMVCO|gpay_libya|FK-GPAY_LIBYA-DEMO-0001|10.5000|LYD",
    "push_reference": "FK-GPAY_LIBYA-DEMO-0001",
    "approval_state": "PENDING_APPROVAL",
    "deep_link_url": "https://sandbox.fake-rails.example/rails/gpay_libya/hosted/deep-link/DEMO-001"
  }
}
```

## Submit / confirm payment

- **Kind:** Endpoint: `submit`
- **Description:** Complete the payment challenge using /confirm.

**Request**

```json
{
  "method": "POST",
  "path": "/confirm",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "X-Timestamp": "1765939200",
    "X-Signature": "<hex-hmac-sha256>",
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

**Response**

```json
{
  "status": 200,
  "body": {
    "reference": "REF-DEMO-001",
    "our_reference": "REF-DEMO-001",
    "provider_reference": "FK-GPAY_LIBYA-DEMO-0001",
    "transaction_id": "FK-GPAY_LIBYA-DEMO-0001",
    "status": "PAID",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-GPAY_LIBYA-DEMO-0001"
  }
}
```

## Inquire payment status

- **Kind:** Endpoint: `verify`
- **Description:** Read the authoritative status from /status/{reference}.

**Request**

```json
{
  "method": "GET",
  "path": "/status/REF-DEMO-001",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "X-Timestamp": "1765939200",
    "X-Signature": "<hex-hmac-sha256>",
    "Accept": "application/json"
  },
  "query": {}
}
```

**Response**

```json
{
  "status": 200,
  "body": {
    "reference": "REF-DEMO-001",
    "our_reference": "REF-DEMO-001",
    "provider_reference": "FK-GPAY_LIBYA-DEMO-0001",
    "transaction_id": "FK-GPAY_LIBYA-DEMO-0001",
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
}
```

## Refund captured payment

- **Kind:** Endpoint: `refund`
- **Description:** Refund via /refund; omit amount for full refund or supply a partial amount.

**Request**

```json
{
  "method": "POST",
  "path": "/refund",
  "headers": {
    "X-API-KEY": "<redacted-api-key>",
    "X-Timestamp": "1765939200",
    "X-Signature": "<hex-hmac-sha256>",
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

**Response**

```json
{
  "status": 200,
  "body": {
    "reference": "REF-DEMO-001",
    "provider_reference": "FK-GPAY_LIBYA-DEMO-0001",
    "provider_refund_ref": "RF-FK-GPAY_LIBYA-DEMO-0001",
    "status": "REFUNDED",
    "success": true,
    "amount": "10.5000",
    "currency": "LYD"
  }
}
```

## Payment paid webhook

- **Kind:** Webhook example
- **Event:** `payment.paid`
- **Description:** Signed callback delivered after capture; the merchant acknowledges quickly and processes idempotently.

**Request**

```json
{
  "method": "POST",
  "url": "https://merchant.example/webhooks/payments",
  "headers": {
    "content-type": "application/json",
    "X-Signature": "<signature>",
    "x-fake-rails-event": "payment.paid"
  },
  "body": {
    "event": "payment.paid",
    "reference": "REF-DEMO-001",
    "our_reference": "REF-DEMO-001",
    "provider_reference": "FK-GPAY_LIBYA-DEMO-0001",
    "transaction_id": "FK-GPAY_LIBYA-DEMO-0001",
    "network_reference": null,
    "amount": "10.5000",
    "currency": "LYD",
    "status": "PAID",
    "env": "SANDBOX",
    "environment": "SANDBOX"
  }
}
```

**Response**

```json
{
  "status": 200,
  "body": {
    "status": "acknowledged"
  }
}
```