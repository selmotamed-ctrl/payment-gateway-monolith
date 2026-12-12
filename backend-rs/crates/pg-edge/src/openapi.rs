//! OpenAPI 3.1 contract document & Merchant Event Platform catalogue (`E-F11`, `E-F08`,
//! `E-F16`).

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalEventSchemaEntry {
    pub event_type: &'static str,
    pub schema_version: &'static str,
    pub description: &'static str,
    pub payload_schema: Value,
}

/// Published merchant event catalogue (`GET /api/v1/external/events/schema`, `E-F08`).
#[must_use]
pub fn published_merchant_event_catalogue() -> Value {
    json!({
        "catalogueVersion": "2.0",
        "events": [
            {
                "type": "payment.succeeded",
                "schemaVersion": "1.0",
                "properties": {
                    "attemptId": { "type": "string", "format": "uuid" },
                    "linkId": { "type": "string", "format": "uuid" },
                    "currency": { "type": "string", "pattern": "^[A-Z]{3}$" },
                    "amount": { "type": "string", "pattern": "^[0-9]+(\\.[0-9]{1,4})?$" }
                },
                "required": ["attemptId", "currency", "amount"]
            },
            {
                "type": "payment.failed",
                "schemaVersion": "1.0",
                "properties": {
                    "attemptId": { "type": "string", "format": "uuid" },
                    "canonicalError": { "type": "string" }
                },
                "required": ["attemptId"]
            },
            {
                "type": "cashout.completed",
                "schemaVersion": "1.0",
                "properties": {
                    "cashoutId": { "type": "string", "format": "uuid" },
                    "currency": { "type": "string" },
                    "amount": { "type": "string" }
                },
                "required": ["cashoutId", "currency", "amount"]
            },
            {
                "type": "dispute.opened",
                "schemaVersion": "1.0",
                "properties": {
                    "disputeId": { "type": "string", "format": "uuid" },
                    "attemptId": { "type": "string", "format": "uuid" },
                    "reason": { "type": "string" }
                },
                "required": ["disputeId", "attemptId"]
            }
        ]
    })
}

/// Generate OpenAPI 3.1 specification for the Merchant External API (`/api/v1/external/openapi.json`,
/// `E-F11` & `E-F16`).
#[must_use]
pub fn external_api_openapi_v31() -> Value {
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Payment Gateway External Merchant API",
            "version": "2.0.0",
            "description": "Keyset-paginated merchant API v2 with scoped Bearer API tokens (v2) and Idempotency-Key enforcement."
        },
        "components": {
            "securitySchemes": {
                "ApiTokenV2": {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "pg_<plane>_<publicId>_<secret> scoped API token"
                }
            },
            "parameters": {
                "IdempotencyKey": {
                    "name": "Idempotency-Key",
                    "in": "header",
                    "required": true,
                    "schema": { "type": "string", "minLength": 8, "maxLength": 128 }
                },
                "CursorParam": {
                    "name": "cursor",
                    "in": "query",
                    "required": false,
                    "schema": { "type": "string" }
                }
            }
        },
        "security": [{ "ApiTokenV2": [] }],
        "paths": {
            "/api/v1/external/links": {
                "get": {
                    "summary": "List payment links (keyset cursor)",
                    "parameters": [{ "$ref": "#/components/parameters/CursorParam" }],
                    "responses": { "200": { "description": "Paginated payment links" } }
                },
                "post": {
                    "summary": "Create payment link",
                    "parameters": [{ "$ref": "#/components/parameters/IdempotencyKey" }],
                    "responses": { "201": { "description": "Created payment link" } }
                }
            },
            "/api/v1/external/payments": {
                "get": {
                    "summary": "List payment attempts (keyset cursor)",
                    "parameters": [{ "$ref": "#/components/parameters/CursorParam" }],
                    "responses": { "200": { "description": "Paginated payment attempts" } }
                }
            },
            "/api/v1/external/events": {
                "get": {
                    "summary": "Replay merchant events by keyset cursor (scope event:read)",
                    "parameters": [
                        { "$ref": "#/components/parameters/CursorParam" },
                        { "name": "types", "in": "query", "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Merchant event page" } }
                }
            },
            "/api/v1/external/events/schema": {
                "get": {
                    "summary": "Published JSON Schemas for merchant event payloads",
                    "responses": { "200": { "description": "Event payload schema catalogue" } }
                }
            },
            "/api/v1/external/payments/{reference}/refund": {
                "post": {
                    "summary": "Request a refund for a settled payment",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "200": { "description": "Refund adjustment queued for approval" } }
                }
            },
            "/api/v1/external/webhooks/endpoints": {
                "get": {
                    "summary": "List webhook endpoints",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "200": { "description": "Webhook endpoints" } }
                },
                "post": {
                    "summary": "Create a webhook endpoint",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "201": { "description": "Created webhook endpoint with signing secret" } }
                }
            },
            "/api/v1/external/webhooks/endpoints/{id}": {
                "delete": {
                    "summary": "Disable/delete a webhook endpoint",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "200": { "description": "Webhook endpoint disabled" } }
                }
            },
            "/api/v1/external/webhooks/deliveries/{id}/redeliver": {
                "post": {
                    "summary": "Queue redelivery for a webhook delivery",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "202": { "description": "Webhook delivery queued" } }
                }
            },
            "/api/v1/external/reports/catalog": {
                "get": {
                    "summary": "List published reports accessible to the merchant",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "200": { "description": "Report catalog" } }
                }
            },
            "/api/v1/external/reports/{code}/execute": {
                "post": {
                    "summary": "Execute a published report",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "200": { "description": "Executed report bundle" } }
                }
            },
            "/api/v1/external/reports/bundles/{bundleId}/assets/{assetKey}/signed-url": {
                "get": {
                    "summary": "Sign a temporary download URL for a report asset",
                    "security": [{ "ApiTokenV2": [] }],
                    "responses": { "200": { "description": "Signed asset download URL" } }
                }
            }
        }
    })
}

/// Deterministic SHA-256 request digest used for `idempotency_records` (`E-F16`).
#[must_use]
pub fn idempotency_request_hash(method: &str, path: &str, canonical_body: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(method.trim().to_ascii_uppercase().as_bytes());
    hasher.update(b"\n");
    hasher.update(path.trim().as_bytes());
    hasher.update(b"\n");
    hasher.update(canonical_body);
    let bytes = hasher.finalize();
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_openapi_31_and_event_catalogue() {
        let doc = external_api_openapi_v31();
        assert_eq!(doc["openapi"], "3.1.0");
        assert!(doc["paths"]["/api/v1/external/events"].is_object());
        assert!(doc["components"]["securitySchemes"]["ApiTokenV2"].is_object());
        let cat = published_merchant_event_catalogue();
        assert_eq!(cat["events"].as_array().map(Vec::len), Some(4));

        let h1 = idempotency_request_hash("post", "/api/v1/external/links", b"{}");
        let h2 = idempotency_request_hash("POST", "/api/v1/external/links", b"{}");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }
}
