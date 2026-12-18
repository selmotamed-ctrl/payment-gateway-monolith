<!-- GENERATED FILE. Source: provider-contracts/mpgs/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — MPGS (Visa/Mastercard)

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### basic_auth — BASIC

- **Profile:** `basic_auth`
- **Type:** `BASIC` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.password`
- **Description:** HTTP Basic authentication; credentials are verified before request processing and never logged.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `Authorization` | `Basic <base64(username:password)>` | Provider authentication header Authorization. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `username` | string | No | Provider API username. |
| `password` | string | Yes | Provider API password. |

**Rotation policy**

```json
{
  "issue": "POST /control/credentials",
  "rotate": "POST /control/credentials/{credentialId}/rotate",
  "revoke": "POST /control/credentials/{credentialId}/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Passwords are sealed at rest and redacted from all logs and portal responses."
}
```

## Request example

```bash
curl -X POST "/rails/mpgs/checkout/sessions" \
  -H 'Authorization: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","subMode":"REDIRECT","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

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
  "verificationSteps": [
    "Read the raw request body.",
    "Compute HMAC-SHA256(NotificationSecret, rawBody) as HEX_LOWER and compare with X-Notification-Secret.",
    "Correlate order.id and dedupe by eventId; perform order inquiry when must_inquire is set."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/credentials",
  "rotate": "POST /control/credentials/{credentialId}/rotate",
  "revoke": "POST /control/credentials/{credentialId}/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "overlapSeconds": 3600,
  "note": "Credentials are scoped per provider source/environment, execution plane and simulated merchant; secrets are sealed and never returned by read APIs."
}
```

Credentials are issued, rotated and revoked through the Fake Rails control plane and bound to the provider source, provider environment, execution plane and simulated merchant. Secrets are write-only in portal responses and are redacted from logs.
