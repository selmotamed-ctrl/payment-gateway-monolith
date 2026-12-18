<!-- GENERATED FILE. Source: provider-contracts/mypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — ماي باي (`mypay`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `token_auth` — `TOKEN_ENDPOINT`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.client_secret`
- الوصف: Short-lived OAuth2 bearer token obtained from the provider token endpoint; requests with missing/expired tokens are refused before side effects.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `Authorization` | `Bearer <access_token>` | Provider authentication header Authorization. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `client_id` | string | لا | OAuth client identifier. |
| `client_secret` | string | نعم | OAuth client secret. |
| `refresh_token` | string | نعم | Rotating refresh token when single-flight refresh is supported. |

### نقطة الحصول على الرمز



```json
{
  "path": "/oauth/token",
  "requestPath": "/oauth/token",
  "legacyPaths": [
    {
      "method": "POST",
      "path": "/auth/token"
    }
  ],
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
  "defaultExpiresInSeconds": 600,
  "headerName": "Authorization",
  "headerScheme": "Bearer"
}
```

### سياسة التدوير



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
  "notes": "Token refresh is single-flight; rotated refresh tokens are persisted to the credential set in one transaction."
}
```

## إصدار الاعتماد وتدويره وإلغاؤه

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate` — يُبطل الاعتماد القديم بعد فترة تداخل قصيرة.
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

تُخزَّن الأسرار مجزّأة/مُجزّأة تجزئة أحادية الاتجاه فقط، ولا تُسجَّل قيم الأسرار الخام في السجلات.

## التحقق من الويب هوك الوارد

```json
{
  "profileId": "MYPAY_SIGNATURE",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-MYPAY-SIGNATURE",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw request body bytes.",
    "Compute HMAC-SHA256(secret, rawBody) as HEX_LOWER and compare in constant time with X-MYPAY-SIGNATURE.",
    "Correlate custom_ref and dedupe by transaction_id."
  ]
}
```

## الروابط

- العربية: [نظرة عامة](mypay/v1/ar/README.md) · [البدء السريع](mypay/v1/ar/getting-started.md) · [المصادقة](mypay/v1/ar/authentication.md) · [الأخطاء](mypay/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
