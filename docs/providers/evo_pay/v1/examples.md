<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Examples — Evo Pay

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

## Initiate payment

- **Kind:** Endpoint: `initiate`
- **Description:** Create a payment using the /Payment endpoint and inspect the client action fields.

**Request**

```json
{
  "method": "POST",
  "path": "/Payment",
  "headers": {
    "X-API-KEY": "<redacted X-API-KEY>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
    "currency": "LYD",
    "wallet_account_id": "WALLET-DEMO-001",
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
    "provider_reference": "FK-EVO_PAY-DEMO-0001",
    "transaction_id": "FK-EVO_PAY-DEMO-0001",
    "status": "AWAITING_CUSTOMER",
    "amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "expires_in_seconds": 900,
    "expires_at": "2026-12-17T00:15:00.000Z",
    "redirect_url": "https://sandbox.fake-rails.example/rails/evo_pay/hosted/redirect/DEMO-001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "qr_payload": "EMVCO|evo_pay|FK-EVO_PAY-DEMO-0001|10.5000|LYD",
    "push_reference": "FK-EVO_PAY-DEMO-0001",
    "approval_state": "PENDING_APPROVAL"
  }
}
```

## Submit / confirm payment

- **Kind:** Endpoint: `payment_status`
- **Description:** Complete the payment challenge using /Payment/{payment_id}.

**Request**

```json
{
  "method": "GET",
  "path": "/Payment/PAY-DEMO-001",
  "headers": {
    "X-API-KEY": "<redacted X-API-KEY>",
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
    "provider_reference": "FK-EVO_PAY-DEMO-0001",
    "transaction_id": "FK-EVO_PAY-DEMO-0001",
    "status": "Captured",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-EVO_PAY-DEMO-0001"
  }
}
```

## Inquire payment status

- **Kind:** Endpoint: `payment_status`
- **Description:** Read the authoritative status from /Payment/{payment_id}.

**Request**

```json
{
  "method": "GET",
  "path": "/Payment/PAY-DEMO-001",
  "headers": {
    "X-API-KEY": "<redacted X-API-KEY>",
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
    "provider_reference": "FK-EVO_PAY-DEMO-0001",
    "transaction_id": "FK-EVO_PAY-DEMO-0001",
    "status": "Captured",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-EVO_PAY-DEMO-0001"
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
    "X-API-KEY": "<redacted X-API-KEY>",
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
    "provider_reference": "FK-EVO_PAY-DEMO-0001",
    "provider_refund_ref": "RF-FK-EVO_PAY-DEMO-0001",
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
    "provider_reference": "FK-EVO_PAY-DEMO-0001",
    "transaction_id": "FK-EVO_PAY-DEMO-0001",
    "network_reference": null,
    "amount": "10.5000",
    "currency": "LYD",
    "status": "Captured",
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