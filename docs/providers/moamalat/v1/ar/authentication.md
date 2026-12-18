<!-- GENERATED FILE. Source: provider-contracts/moamalat/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — معاملات NPG (`moamalat`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `request_signature` — `REQUEST_SIGNATURE`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.MerchantSecretKey`
- الوصف: Request-signature authentication: merchant identifier, timestamp and HMAC-SHA256 signature over the canonical request fields.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `X-MID` | `<merchant-id>` | Provider authentication header X-MID. |
| `X-Timestamp` | `<unix-seconds>` | Provider authentication header X-Timestamp. |
| `X-SecureHash` | `<hex-hmac-sha256>` | Provider authentication header X-SecureHash. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `merchant_id` | string | لا | Merchant/terminal identifier header. |
| `secret_key` | string | نعم | HMAC signing secret (hex-encoded where the provider profile requires it). |
| `secret_encoding` | string | لا | Secret key encoding (HEX). |

### توقيع الطلب



```json
{
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_UPPER",
  "secretEncoding": "HEX",
  "signatureHeader": "X-SecureHash",
  "timestampHeader": "X-Timestamp",
  "includedFields": [
    "Amount",
    "DateTimeLocalTrxn",
    "MerchantId",
    "MerchantReference",
    "TerminalId"
  ],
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
  "notes": "Signature secrets rotate with an overlap window; timestamps outside the tolerance are rejected."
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
  "profileId": "MOAMALAT_INBOUND_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "timestamp",
  "timestampToleranceSeconds": 300,
  "verificationSteps": [
    "Read the timestamp field/header and reject requests outside tolerance.",
    "Recompute sorted key=value pairs from the signed fields and HMAC-SHA256 with the webhook secret.",
    "Compare as HEX_LOWER in constant time with X-Signature; correlate MerchantReference and dedupe by TransactionId."
  ]
}
```

## الروابط

- العربية: [نظرة عامة](moamalat/v1/ar/README.md) · [البدء السريع](moamalat/v1/ar/getting-started.md) · [المصادقة](moamalat/v1/ar/authentication.md) · [الأخطاء](moamalat/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
