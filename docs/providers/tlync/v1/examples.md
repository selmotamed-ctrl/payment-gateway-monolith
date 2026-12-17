<!-- GENERATED FILE. Source: provider-contracts/tlync/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Examples — Tadawul T-LYNC

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

## Initiate payment

- **Kind:** Endpoint: `initiate`
- **Description:** Create a payment using the /payment/create endpoint and inspect the client action fields.

**Request**

```json
{
  "method": "POST",
  "path": "/payment/create",
  "headers": {
    "X-Store-Token": "<redacted X-Store-Token>",
    "X-Store-Id": "<redacted X-Store-Id>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "customer_mobile": "0910000001",
    "customer_email": "payer@example.com",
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
    "provider_reference": "FK-TLYNC-DEMO-0001",
    "transaction_id": "FK-TLYNC-DEMO-0001",
    "status": "AWAITING_CUSTOMER",
    "amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "expires_in_seconds": 900,
    "expires_at": "2026-12-17T00:15:00.000Z",
    "redirect_url": "https://sandbox.fake-rails.example/rails/tlync/hosted/redirect/DEMO-001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel"
  }
}
```

## Submit / confirm payment

- **Kind:** Endpoint: `submit`
- **Description:** Complete the payment challenge using /receipt/transaction.

**Request**

```json
{
  "method": "POST",
  "path": "/receipt/transaction",
  "headers": {
    "X-Store-Token": "<redacted X-Store-Token>",
    "X-Store-Id": "<redacted X-Store-Id>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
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
    "provider_reference": "FK-TLYNC-DEMO-0001",
    "transaction_id": "FK-TLYNC-DEMO-0001",
    "status": "SUCCESS",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-TLYNC-DEMO-0001"
  }
}
```

## Inquire payment status

- **Kind:** Endpoint: `submit`
- **Description:** Read the authoritative status from /receipt/transaction.

**Request**

```json
{
  "method": "POST",
  "path": "/receipt/transaction",
  "headers": {
    "X-Store-Token": "<redacted X-Store-Token>",
    "X-Store-Id": "<redacted X-Store-Id>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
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
    "provider_reference": "FK-TLYNC-DEMO-0001",
    "transaction_id": "FK-TLYNC-DEMO-0001",
    "status": "SUCCESS",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-TLYNC-DEMO-0001"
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
    "X-Store-Token": "<redacted X-Store-Token>",
    "X-Store-Id": "<redacted X-Store-Id>",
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
    "provider_reference": "FK-TLYNC-DEMO-0001",
    "provider_refund_ref": "RF-FK-TLYNC-DEMO-0001",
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
    "provider_reference": "FK-TLYNC-DEMO-0001",
    "transaction_id": "FK-TLYNC-DEMO-0001",
    "network_reference": null,
    "amount": "10.5000",
    "currency": "LYD",
    "status": "SUCCESS",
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