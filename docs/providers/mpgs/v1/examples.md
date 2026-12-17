<!-- GENERATED FILE. Source: provider-contracts/mpgs/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Examples — MPGS (Visa/Mastercard)

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

## Initiate payment

- **Kind:** Endpoint: `initiate`
- **Description:** Create a payment using the /checkout/sessions endpoint and inspect the client action fields.

**Request**

```json
{
  "method": "POST",
  "path": "/checkout/sessions",
  "headers": {
    "Authorization": "Basic <redacted-base64>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.50",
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
    "provider_reference": "FK-MPGS-DEMO-0001",
    "transaction_id": "FK-MPGS-DEMO-0001",
    "status": "AWAITING_CUSTOMER",
    "amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "expires_in_seconds": 900,
    "expires_at": "2026-12-17T00:15:00.000Z",
    "redirect_url": "https://sandbox.fake-rails.example/rails/mpgs/hosted/redirect/DEMO-001",
    "return_url": "https://merchant.example/return",
    "cancel_url": "https://merchant.example/cancel",
    "session_id": "SES-DEMO-001",
    "widget_url": "https://sandbox.fake-rails.example/rails/mpgs/hosted/widget-frame?session=SES-DEMO-001"
  }
}
```

## Submit / confirm payment

- **Kind:** Endpoint: `order_status`
- **Description:** Complete the payment challenge using /order/{order_id}.

**Request**

```json
{
  "method": "GET",
  "path": "/order/ORD-DEMO-001",
  "headers": {
    "Authorization": "Basic <redacted-base64>",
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
    "provider_reference": "FK-MPGS-DEMO-0001",
    "transaction_id": "FK-MPGS-DEMO-0001",
    "status": "CAPTURED",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-MPGS-DEMO-0001"
  }
}
```

## Inquire payment status

- **Kind:** Endpoint: `order_status`
- **Description:** Read the authoritative status from /order/{order_id}.

**Request**

```json
{
  "method": "GET",
  "path": "/order/ORD-DEMO-001",
  "headers": {
    "Authorization": "Basic <redacted-base64>",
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
    "provider_reference": "FK-MPGS-DEMO-0001",
    "transaction_id": "FK-MPGS-DEMO-0001",
    "status": "CAPTURED",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-MPGS-DEMO-0001"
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
    "Authorization": "Basic <redacted-base64>",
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
    "provider_reference": "FK-MPGS-DEMO-0001",
    "provider_refund_ref": "RF-FK-MPGS-DEMO-0001",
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
    "X-Notification-Secret": "<signature>",
    "x-fake-rails-event": "payment.paid"
  },
  "body": {
    "event": "payment.paid",
    "reference": "REF-DEMO-001",
    "our_reference": "REF-DEMO-001",
    "provider_reference": "FK-MPGS-DEMO-0001",
    "transaction_id": "FK-MPGS-DEMO-0001",
    "network_reference": null,
    "amount": "10.5000",
    "currency": "LYD",
    "status": "CAPTURED",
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