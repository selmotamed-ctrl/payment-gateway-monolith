<!-- GENERATED FILE. Source: provider-contracts/mpgs/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — MPGS (Visa/Mastercard)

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
  "provider_reference": "FK-MPGS-DEMO-0001",
  "transaction_id": "FK-MPGS-DEMO-0001",
  "network_reference": null,
  "amount": "10.5000",
  "currency": "LYD",
  "status": "CAPTURED",
  "env": "SANDBOX",
  "environment": "SANDBOX"
}
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | MPGS_NOTIFICATION_VERIFY |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | RAW_BODY |
| `outputEncoding` | HEX_LOWER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-Notification-Secret |
| `timestampHeader` | — |
| `timestampToleranceSeconds` | 0 |
| `canonicalString` | raw request body bytes (no re-serialization) |
| `verificationSteps` | ["Read the raw request body.","Compute HMAC-SHA256(NotificationSecret, rawBody) as HEX_LOWER and compare with X-Notification-Secret.","Correlate order.id and dedupe by eventId; perform order inquiry when must_inquire is set."] |

### Verification steps

1. Read the raw request body.
2. Compute HMAC-SHA256(NotificationSecret, rawBody) as HEX_LOWER and compare with X-Notification-Secret.
3. Correlate order.id and dedupe by eventId; perform order inquiry when must_inquire is set.

### Reproducible signing profile

```json
{
  "profileId": "MPGS_NOTIFICATION_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Notification-Secret",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "canonicalString": "raw request body bytes (no re-serialization)"
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "order.id",
  "dedupeKeyField": "eventId",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | CAPTURED | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | FAILURE | DECLINED |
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
| WEBHOOK | mpgs | `mpgs-webhook` | HMAC_BODY | X-Notification-Secret | 0 | {"AUTHORISATION":"VERIFYING","CAPTURE":"SUCCEEDED","REVERSAL":"FAILED"} | true | 200 |
| RETURN_URL | mpgs | `mpgs-return` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
| POLL | mpgs | `mpgs-poll` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
