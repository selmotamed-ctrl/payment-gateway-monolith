<!-- GENERATED FILE. Source: provider-contracts/sadad/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — Sadad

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
| `X-API-KEY` | `<store-id>` | Provider authentication header X-API-KEY. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `access_token` | string | Yes | Permanent provider access token. |
| `api_key` | string | No | Optional API key/identifier header. |

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/sadad/issue",
  "rotate": "POST /control/v1/credentials/sadad/rotate",
  "revoke": "POST /control/v1/credentials/sadad/revoke",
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
curl -X POST "/rails/sadad/verify" \
  -H 'Authorization: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","customer_mobile":"0910000001","birth_year":"1990","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

```json
{
  "profileId": "WEBHOOK_HMAC_SHA256",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 300,
  "verificationSteps": [
    "Read the raw request body and headers.",
    "Compute HMAC-SHA256 over sorted key=value pairs and compare with X-Signature in constant time.",
    "Correlate the attempt reference and deduplicate by event_id; for IP-allowlist channels also reject untrusted peers."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/sadad/issue",
  "rotate": "POST /control/v1/credentials/sadad/rotate",
  "revoke": "POST /control/v1/credentials/sadad/revoke",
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
