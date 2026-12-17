<!-- GENERATED FILE. Source: provider-contracts/mobicash/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — MobiCash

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
  "provider_reference": "FK-MOBICASH-DEMO-0001",
  "transaction_id": "FK-MOBICASH-DEMO-0001",
  "network_reference": null,
  "amount": "10.5000",
  "currency": "LYD",
  "status": "SUCCESS",
  "env": "SANDBOX",
  "environment": "SANDBOX"
}
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | DPAY_WEBHOOK_VERIFY |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | TIMESTAMP_DOT_RAW_BODY |
| `outputEncoding` | HEX_LOWER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-Signature |
| `timestampHeader` | timestamp |
| `timestampToleranceSeconds` | 0 |
| `canonicalString` | {timestamp}.{raw_body} |
| `verificationSteps` | ["Read the raw request body and signing headers without re-serializing the body.","Verify HMAC_SHA256 using TIMESTAMP_DOT_RAW_BODY (HEX_LOWER).","Correlate the provider reference and deduplicate using the channel dedupe key before side effects."] |

### Verification steps

1. Read the raw request body and signing headers without re-serializing the body.
2. Verify HMAC_SHA256 using TIMESTAMP_DOT_RAW_BODY (HEX_LOWER).
3. Correlate the provider reference and deduplicate using the channel dedupe key before side effects.

### Reproducible signing profile

```json
{
  "profileId": "DPAY_WEBHOOK_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "TIMESTAMP_DOT_RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "timestamp",
  "timestampToleranceSeconds": 0,
  "canonicalString": "{timestamp}.{raw_body}"
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "provider_reference",
  "dedupeKeyField": "event_id",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | SUCCESS | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | FAILED | DECLINED |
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
| WEBHOOK | mobicash | `mobicash-webhook` | HMAC_BODY | X-Signature | 0 | {"PAID":"SUCCEEDED","FAILED":"FAILED","PENDING":"VERIFYING"} | true | 200 |
| STATEMENT | mobicash | `mobicash-statement` | NONE_PLUS_INQUIRY | — | 300 | {"SETTLED":"SUCCEEDED"} | true | 200 |
