<!-- GENERATED FILE. Source: provider-contracts/edfali/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — Edfali

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### api_key — API_KEY

- **Profile:** `api_key`
- **Type:** `API_KEY` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.secret_key`
- **Description:** API key authentication (X-API-KEY). Applied on every request before any state mutation.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `api_key` | string | Yes | Provider API key. |

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/edfali/issue",
  "rotate": "POST /control/v1/credentials/edfali/rotate",
  "revoke": "POST /control/v1/credentials/edfali/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Credentials are bound to the provider environment and execution plane; secrets are redacted from logs."
}
```

## Request example

```bash
curl -X POST "/rails/edfali/verify" \
  -H 'X-API-KEY: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","customer_mobile":"0910000001","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

```json
{
  "profileId": "PLUTU_CALLBACK_HASH",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_VALUES_HASH",
  "outputEncoding": "HEX_UPPER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw callback body and exclude the `hashed` field.",
    "Collect leaf values, sort them, compute HMAC-SHA256 with the provider callback secret and encode HEX_UPPER.",
    "Compare with X-Signature; correlate invoice_no and dedupe by transaction_id."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/edfali/issue",
  "rotate": "POST /control/v1/credentials/edfali/rotate",
  "revoke": "POST /control/v1/credentials/edfali/revoke",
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
