<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — لاي باي (`cbl_lypay`)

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

### نقطة الحصول على الرمز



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

## الروابط

- العربية: [نظرة عامة](cbl_lypay/v1/ar/README.md) · [البدء السريع](cbl_lypay/v1/ar/getting-started.md) · [المصادقة](cbl_lypay/v1/ar/authentication.md) · [الأخطاء](cbl_lypay/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
