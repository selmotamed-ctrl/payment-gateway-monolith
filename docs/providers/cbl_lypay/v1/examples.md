<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Examples — CBL LYPay

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

## Initiate payment

- **Kind:** Endpoint: `initiate`
- **Description:** Create a payment using the /api/v1/payments/funds-transfers endpoint and inspect the client action fields.

**Request**

```json
{
  "method": "POST",
  "path": "/api/v1/payments/funds-transfers",
  "headers": {
    "Authorization": "Bearer <redacted-access-token>",
    "Content-Type": "application/json",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.500",
    "currency": "LYD",
    "customer_alias": "demo-customer",
    "subMode": "PUSH_APPROVAL",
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
    "provider_reference": "FK-CBL_LYPAY-DEMO-0001",
    "transaction_id": "FK-CBL_LYPAY-DEMO-0001",
    "status": "AWAITING_CUSTOMER",
    "amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "expires_in_seconds": 900,
    "expires_at": "2026-12-17T00:15:00.000Z",
    "qr_payload": "EMVCO|cbl_lypay|FK-CBL_LYPAY-DEMO-0001|10.5000|LYD",
    "push_reference": "FK-CBL_LYPAY-DEMO-0001",
    "approval_state": "PENDING_APPROVAL"
  }
}
```

## Submit / confirm payment

- **Kind:** Endpoint: `submit`
- **Description:** Complete the payment challenge using /api/v1/payments/funds-transfers/{transfer_uuid}/confirm.

**Request**

```json
{
  "method": "POST",
  "path": "/api/v1/payments/funds-transfers/TRF-DEMO-001/confirm",
  "headers": {
    "Authorization": "Bearer <redacted-access-token>",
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
    "provider_reference": "FK-CBL_LYPAY-DEMO-0001",
    "transaction_id": "FK-CBL_LYPAY-DEMO-0001",
    "status": "Confirmed",
    "success": true,
    "amount": "10.5000",
    "settled_amount": "10.5000",
    "currency": "LYD",
    "env": "SANDBOX",
    "environment": "SANDBOX",
    "bank_reference": "FK-CBL_LYPAY-DEMO-0001"
  }
}
```

## Inquire payment status

- **Kind:** Endpoint: `verify`
- **Description:** Read the authoritative status from /api/v1/payments/funds-transfers/enquiry.

**Request**

```json
{
  "method": "GET",
  "path": "/api/v1/payments/funds-transfers/enquiry",
  "headers": {
    "Authorization": "Bearer <redacted-access-token>",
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
    "provider_reference": "FK-CBL_LYPAY-DEMO-0001",
    "transaction_id": "FK-CBL_LYPAY-DEMO-0001",
    "network_reference": "NET-DEMO-0001",
    "status": "Confirmed",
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
    "Authorization": "Bearer <redacted-access-token>",
    "Content-Type": "application/json",
    "Idempotency-Key": "idem-demo-001",
    "Accept": "application/json"
  },
  "body": {
    "reference": "REF-DEMO-001",
    "amount": "10.500",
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
    "provider_reference": "FK-CBL_LYPAY-DEMO-0001",
    "provider_refund_ref": "RF-FK-CBL_LYPAY-DEMO-0001",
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
    "provider_reference": "FK-CBL_LYPAY-DEMO-0001",
    "transaction_id": "FK-CBL_LYPAY-DEMO-0001",
    "network_reference": "NET-DEMO-0001",
    "amount": "10.5000",
    "currency": "LYD",
    "status": "Confirmed",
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