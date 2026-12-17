<!-- GENERATED FILE. Source: provider-contracts/moamalat/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Examples — Moamalat NPG

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

## Initiate payment

- **Kind:** Endpoint: `initiate`
- **Description:** Create a payment using the /sessions endpoint and inspect the client action fields.

**Request**

```json
{
  "method": "POST",
  "path": "/sessions",
  "headers": {
    "X-MID": "<redacted X-MID>",
    "X-Timestamp": "1765939200",
    "X-SecureHash": "<redacted X-SecureHash>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10500",
    "currency": "LYD",
    "subMode": "REDIRECT",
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
    "provider_reference": "FK-MOAMALAT-DEMO-0001",
    "transaction_id": "FK-MOAMALAT-DEMO-0001",
    "status": "AWAITING_CUSTOMER",
    "amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "expires_in_seconds": 900,
    "expires_at": "2026-12-17T00:15:00.000Z",
    "redirect_url": "https://sandbox.fake-rails.example/rails/moamalat/hosted/redirect/DEMO-001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "session_id": "SES-DEMO-001",
    "widget_url": "https://sandbox.fake-rails.example/rails/moamalat/hosted/widget-frame?session=SES-DEMO-001"
  }
}
```

## Submit / confirm payment

- **Kind:** Endpoint: `submit`
- **Description:** Complete the payment challenge using /GetTransactionStatus.

**Request**

```json
{
  "method": "GET",
  "path": "/GetTransactionStatus",
  "headers": {
    "X-MID": "<redacted X-MID>",
    "X-Timestamp": "1765939200",
    "X-SecureHash": "<redacted X-SecureHash>",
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
    "provider_reference": "FK-MOAMALAT-DEMO-0001",
    "transaction_id": "FK-MOAMALAT-DEMO-0001",
    "status": "ActionCode=00",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-MOAMALAT-DEMO-0001"
  }
}
```

## Inquire payment status

- **Kind:** Endpoint: `verify`
- **Description:** Read the authoritative status from /FilterTransactions.

**Request**

```json
{
  "method": "POST",
  "path": "/FilterTransactions",
  "headers": {
    "X-MID": "<redacted X-MID>",
    "X-Timestamp": "1765939200",
    "X-SecureHash": "<redacted X-SecureHash>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "merchant_reference": "REF-DEMO-001",
    "transaction_id": "FK-MOAMALAT-DEMO-0001"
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
    "provider_reference": "FK-MOAMALAT-DEMO-0001",
    "transaction_id": "FK-MOAMALAT-DEMO-0001",
    "network_reference": "NET-DEMO-0001",
    "status": "ActionCode=00",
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
    "X-MID": "<redacted X-MID>",
    "X-Timestamp": "1765939200",
    "X-SecureHash": "<redacted X-SecureHash>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10500",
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
    "provider_reference": "FK-MOAMALAT-DEMO-0001",
    "provider_refund_ref": "RF-FK-MOAMALAT-DEMO-0001",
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
    "timestamp": "1765939200",
    "x-fake-rails-event": "payment.paid"
  },
  "body": {
    "event": "payment.paid",
    "reference": "REF-DEMO-001",
    "our_reference": "REF-DEMO-001",
    "provider_reference": "FK-MOAMALAT-DEMO-0001",
    "transaction_id": "FK-MOAMALAT-DEMO-0001",
    "network_reference": "NET-DEMO-0001",
    "amount": "10.5000",
    "currency": "LYD",
    "status": "ActionCode=00",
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