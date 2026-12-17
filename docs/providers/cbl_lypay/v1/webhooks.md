<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — CBL LYPay

Webhooks are signed outbound HTTPS callbacks delivered from Fake Rails to the merchant/core inbound endpoint bound to the same execution plane. The provider never reaches across planes.

## Envelope

- **Content type:** `application/json`
- **Event field:** `event`
- **Correlation fields:** `our_reference`, `reference`, `provider_reference`, `transaction_id`, `network_reference`

```json
{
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
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | LYPAY_WEBHOOK_VERIFY |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | TIMESTAMP_DOT_RAW_BODY |
| `outputEncoding` | HEX_LOWER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-Signature |
| `timestampHeader` | timestamp |
| `timestampToleranceSeconds` | 300 |
| `canonicalString` | {timestamp}.{raw_body} |
| `verificationSteps` | ["Read the timestamp header and reject requests outside the 300s tolerance.","Compute HMAC-SHA256(secret, `${timestamp}.${rawBody}`) and compare in constant time with X-Signature.","Correlate merchantRef and dedupe by eventId."] |

### Verification steps

1. Read the timestamp header and reject requests outside the 300s tolerance.
2. Compute HMAC-SHA256(secret, `${timestamp}.${rawBody}`) and compare in constant time with X-Signature.
3. Correlate merchantRef and dedupe by eventId.

### Reproducible signing profile

```json
{
  "profileId": "LYPAY_WEBHOOK_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "TIMESTAMP_DOT_RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "timestamp",
  "timestampToleranceSeconds": 300,
  "canonicalString": "{timestamp}.{raw_body}"
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "merchantRef",
  "dedupeKeyField": "eventId",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | Confirmed | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | Declined | DECLINED |
| `payment.cancelled` | Payment cancelled before completion. | CANCELLED | CANCELLED |
| `payment.voided` | Authorization voided before capture. | VOIDED | VOIDED |
| `payment.reversed` | Payment reversed / chargeback outcome recorded. | REVERSED | CHARGEBACK_REVERSED |

## Retry and acknowledgement

### Retry policy

```json
{
  "maxAttempts": 5,
  "backoffSeconds": [
    1,
    2,
    4,
    8,
    16
  ],
  "deliverySemantics": "at-least-once",
  "duplicatePossible": true,
  "ordering": "not guaranteed",
  "targetAllowlist": "CORE_INBOUND_BASE_URL host plus explicit webhook allowed hosts; validated at creation and send time."
}
```

### Acknowledgement

```json
{
  "status": 200,
  "expected": "any 2xx response within the timeout",
  "timeoutMs": 10000,
  "retryOn": "network error, 429 or 5xx",
  "body": "{\"status\":\"acknowledged\"}"
}
```

## Blueprint confirmation channels

| Type | Rail | Path token | Verify method | Signature header | Timestamp tolerance | Event map | Must inquire | Ack status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| WEBHOOK | lypay | `cbl-lypay-webhook` | HMAC_BODY | X-Signature | 300 | {"transaction_status_update":"VERIFYING","transaction_credit_notice":"SUCCEEDED"} | true | 200 |
| POLL | lypay | `cbl-lypay-poll` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
