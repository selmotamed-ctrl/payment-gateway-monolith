<!-- GENERATED FILE. Source: provider-contracts/mobicash/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — MobiCash

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### bearer_token — PERMANENT_TOKEN

- **Profile:** `bearer_token`
- **Type:** `PERMANENT_TOKEN` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.access_token`
- **Description:** Permanent bearer token presented in the Authorization header (with optional secondary API key header).

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `Authorization` | `Bearer <access_token>` | Provider authentication header Authorization. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `access_token` | string | Yes | Permanent provider access token. |

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/mobicash/issue",
  "rotate": "POST /control/v1/credentials/mobicash/rotate",
  "revoke": "POST /control/v1/credentials/mobicash/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Tokens are write-only in portal responses and bound to the credential set's provider environment."
}
```

## Request example

```bash
curl -X POST "/rails/mobicash/payment" \
  -H 'Authorization: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","card_number":"0912000001","customer_mobile":"0910000001","subMode":"OTP_PULL","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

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
  "verificationSteps": [
    "Read the raw request body and signing headers without re-serializing the body.",
    "Verify HMAC_SHA256 using TIMESTAMP_DOT_RAW_BODY (HEX_LOWER).",
    "Correlate the provider reference and deduplicate using the channel dedupe key before side effects."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/mobicash/issue",
  "rotate": "POST /control/v1/credentials/mobicash/rotate",
  "revoke": "POST /control/v1/credentials/mobicash/revoke",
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
