<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — Evo Pay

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
  "provider_reference": "FK-EVO_PAY-DEMO-0001",
  "transaction_id": "FK-EVO_PAY-DEMO-0001",
  "network_reference": null,
  "amount": "10.5000",
  "currency": "LYD",
  "status": "Captured",
  "env": "SANDBOX",
  "environment": "SANDBOX"
}
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | EVO_PAY_SIGNATURE |
| `algorithm` | RSA_SHA256 |
| `canonicalizationMode` | JSON_CANONICAL |
| `outputEncoding` | BASE64 |
| `secretEncoding` | PEM |
| `signatureHeader` | X-Signature |
| `timestampHeader` | — |
| `timestampToleranceSeconds` | 0 |
| `canonicalString` | JSON_CANONICAL of merchantTransInfo and transAmount; RSA-SHA256 signature; BASE64 output. |
| `verificationSteps` | ["Read the raw request body without re-serializing it.","Verify X-Signature with the provider's RSA public key using RSA-SHA256/PKCS#1 v1.5.","Correlate merchantTransInfo.merchantTransID to the attempt/merchant reference and dedupe by eventId."] |

### Verification steps

1. Read the raw request body without re-serializing it.
2. Verify X-Signature with the provider's RSA public key using RSA-SHA256/PKCS#1 v1.5.
3. Correlate merchantTransInfo.merchantTransID to the attempt/merchant reference and dedupe by eventId.

### Reproducible signing profile

```json
{
  "profileId": "EVO_PAY_SIGNATURE",
  "algorithm": "RSA_SHA256",
  "canonicalizationMode": "JSON_CANONICAL",
  "outputEncoding": "BASE64",
  "secretEncoding": "PEM",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "canonicalString": "JSON_CANONICAL of merchantTransInfo and transAmount; RSA-SHA256 signature; BASE64 output."
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "merchantTransInfo.merchantTransID",
  "dedupeKeyField": "eventId",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | Captured | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | Failed | DECLINED |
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
| WEBHOOK | evo_pay | `evo-pay-webhook` | RSA | X-Signature | 0 | {"CAPTURED":"SUCCEEDED","FAILED":"FAILED"} | true | 200 |
| POLL | evo_pay | `evo-pay-poll` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
