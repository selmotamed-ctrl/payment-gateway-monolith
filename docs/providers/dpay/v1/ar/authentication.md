<!-- GENERATED FILE. Source: provider-contracts/dpay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — دي باي (`dpay`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `api_key` — `API_KEY`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.secret_key`
- الوصف: Static API key supplied in the X-API-KEY header. Every request is authenticated before any state mutation.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `api_key` | string | نعم | Provider API key. |
| `api_secret` | string | نعم | Optional provider secret used for signed requests. |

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
  "notes": "Credentials are scoped per provider, provider environment, execution plane and simulated merchant."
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
  "profileId": "DPAY_WEBHOOK_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "TIMESTAMP_DOT_RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-DPay-Signature",
  "timestampHeader": "X-DPay-Timestamp",
  "timestampToleranceSeconds": 300,
  "verificationSteps": [
    "Read X-DPay-Timestamp and reject requests outside the 300s tolerance.",
    "Compute HMAC-SHA256(secret, `${timestamp}.${rawBody}`) and compare with X-DPay-Signature in constant time.",
    "Correlate reference/dedupe event_id."
  ]
}
```

## الروابط

- العربية: [نظرة عامة](dpay/v1/ar/README.md) · [البدء السريع](dpay/v1/ar/getting-started.md) · [المصادقة](dpay/v1/ar/authentication.md) · [الأخطاء](dpay/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
