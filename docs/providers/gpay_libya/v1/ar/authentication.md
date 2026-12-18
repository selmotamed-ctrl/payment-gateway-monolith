<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — جي باي ليبيا (`gpay_libya`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `request_signature` — `REQUEST_SIGNATURE`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.secret_key`
- الوصف: Signed provider request: API key header, Unix timestamp and HMAC-SHA256 signature over canonicalized request fields.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |
| `X-Timestamp` | `<unix-seconds>` | Provider authentication header X-Timestamp. |
| `X-Signature` | `<hex-hmac-sha256>` | Provider authentication header X-Signature. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `api_key` | string | نعم | Provider API key identifier (X-API-KEY). |
| `secret_key` | string | نعم | HMAC signing secret. |

### توقيع الطلب



```json
{
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "X-Timestamp",
  "canonicalTemplate": "sorted key=value pairs joined by '&'",
  "timestampToleranceSeconds": 300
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
  "notes": "Rotate signing secret without downtime; old secret remains valid for the overlap window."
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

## الروابط

- العربية: [نظرة عامة](gpay_libya/v1/ar/README.md) · [البدء السريع](gpay_libya/v1/ar/getting-started.md) · [المصادقة](gpay_libya/v1/ar/authentication.md) · [الأخطاء](gpay_libya/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
