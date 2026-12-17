<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — CBL LYPay

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### token_auth — TOKEN_ENDPOINT

- **Profile:** `token_auth`
- **Type:** `TOKEN_ENDPOINT` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.client_secret`
- **Description:** Short-lived OAuth2 bearer token obtained from the provider token endpoint; requests with missing/expired tokens are refused before side effects.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `Authorization` | `Bearer <access_token>` | Provider authentication header Authorization. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `client_id` | string | No | OAuth client identifier. |
| `client_secret` | string | Yes | OAuth client secret. |

**Token endpoint**

```json
{
  "path": "/api/v1/auth/token",
  "requestPath": "/api/v1/auth/token",
  "legacyPaths": [],
  "method": "POST",
  "contentType": "application/x-www-form-urlencoded",
  "grantType": "client_credentials",
  "requestFields": [
    "grant_type",
    "client_id",
    "client_secret"
  ],
  "accessTokenSelector": "access_token",
  "expiresInSelector": "expires_in",
  "responseContentType": "application/json",
  "tokenType": "Bearer",
  "defaultExpiresInSeconds": 3600,
  "headerName": "Authorization",
  "headerScheme": "Bearer"
}
```

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/cbl_lypay/issue",
  "rotate": "POST /control/v1/credentials/cbl_lypay/rotate",
  "revoke": "POST /control/v1/credentials/cbl_lypay/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Token refresh is single-flight; rotated refresh tokens are persisted to the credential set in one transaction."
}
```

## Request example

```bash
curl -X POST "/rails/cbl_lypay/api/v1/payments/funds-transfers" \
  -H 'Authorization: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.500","currency":"LYD","customer_alias":"demo-customer","subMode":"PUSH_APPROVAL","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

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
  "verificationSteps": [
    "Read the timestamp header and reject requests outside the 300s tolerance.",
    "Compute HMAC-SHA256(secret, `${timestamp}.${rawBody}`) and compare in constant time with X-Signature.",
    "Correlate merchantRef and dedupe by eventId."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/cbl_lypay/issue",
  "rotate": "POST /control/v1/credentials/cbl_lypay/rotate",
  "revoke": "POST /control/v1/credentials/cbl_lypay/revoke",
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
