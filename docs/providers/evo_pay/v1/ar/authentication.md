<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — إيفو باي (`evo_pay`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `api_key` — `API_KEY`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.secret_key`
- الوصف: API key authentication (X-API-KEY). Applied on every request before any state mutation.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `api_key` | string | نعم | Provider API key. |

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
  "notes": "Credentials are bound to the provider environment and execution plane; secrets are redacted from logs."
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
  "profileId": "EVO_PAY_SIGNATURE",
  "algorithm": "RSA_SHA256",
  "canonicalizationMode": "JSON_CANONICAL",
  "outputEncoding": "BASE64",
  "secretEncoding": "PEM",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw request body without re-serializing it.",
    "Verify X-Signature with the provider's RSA public key using RSA-SHA256/PKCS#1 v1.5.",
    "Correlate merchantTransInfo.merchantTransID to the attempt/merchant reference and dedupe by eventId."
  ]
}
```

## الروابط

- العربية: [نظرة عامة](evo_pay/v1/ar/README.md) · [البدء السريع](evo_pay/v1/ar/getting-started.md) · [المصادقة](evo_pay/v1/ar/authentication.md) · [الأخطاء](evo_pay/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
