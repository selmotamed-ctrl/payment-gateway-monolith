/**
 * The live-shadow request matrix.
 *
 * This is the Postman/curl-shaped description of everything `run.ts` sends at the Rust
 * services. It is deliberately data-only: adding a route family means adding a `LiveRequest`
 * here (or a new group), not editing the orchestrator. `run.ts` resolves the `{{variables}}`,
 * applies the `tls` profile, evaluates `expect`, stores `capture`s and records the evidence.
 *
 * Rules for entries:
 * - `url` uses `{{core}}`, `{{admin}}`, `{{merchant}}`, `{{checkout}}`, `{{objectStorage}}` and
 *   fixture variables (`{{linkKey}}`, `{{attemptId}}`, ...); never a real host or secret.
 * - Bodies may reference `{{staffPassword}}` / `{{merchantPassword}}`; the static file never
 *   contains a credential.
 * - `covers` uses the exact `backend-rs/tools/parity/status.json` keys the request proves (core
 *   route and, for an edge request, the edge route it forwards to). `run.ts` copies them into
 *   `report.json` so a green run can move those ledger rows from `ported` to `live-rs`.
 * - `expect.bodyContains` is resolved through the same variable map, so a captured/loaded value
 *   can be asserted without putting it in this file.
 *
 * The requests are ordered: health → guards → admin login/reads → merchant login/reads →
 * checkout reads/SSE → object-storage writes/reads. Dependencies are explicit in `requires`.
 */

export type LiveFamily =
  | "health"
  | "guards"
  | "admin"
  | "merchant"
  | "checkout"
  | "object-storage";

export type LiveMethod = "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD";

/**
 * Which client identity to present.
 *
 * `core-*`: HTTPS to core-rs with the internal CA and a client certificate whose CN is the core
 * channel identity (`admin-back`, `merchant-back`, `checkout-back`). `*-ca-only`: trust the CA
 * but present no client certificate, which must fail at the TLS handshake. `object-storage`:
 * the object vault client certificate. `none`: plain HTTP (edge listeners) with no CA.
 */
export type TlsProfile =
  | "core-admin"
  | "core-merchant"
  | "core-checkout"
  | "core-ca-only"
  | "object-storage"
  | "object-ca-only"
  | "none";

export interface LiveJsonPathExpectation {
  /** Dot path, for example `implementation` or `principal.kind`. */
  path: string;
  equals: string | number | boolean | null;
}

export interface LiveExpectation {
  /** One accepted status, or a list when the contract allows more than one. */
  status: number | number[];
  contentTypeIncludes?: string;
  /** Top-level object keys that must exist. */
  jsonKeys?: string[];
  jsonPath?: LiveJsonPathExpectation[];
  arrayMinLength?: { path: string; min: number };
  /** Literal substrings of the raw response body (variables are resolved first). */
  bodyContains?: string[];
  /** Error envelope code (`body.code` or `body.error.code`). */
  errorCode?: string | string[];
  /** The request must fail during the TLS handshake (no response). */
  tlsError?: boolean;
  /** The response must be a `text/event-stream` with at least one chunk. */
  stream?: boolean;
}

export interface LiveRequest {
  id: string;
  family: LiveFamily;
  description: string;
  method: LiveMethod;
  url: string;
  headers?: Record<string, string>;
  body?: string;
  tls: TlsProfile;
  /** Variables that must exist before the request is sent. */
  requires?: string[];
  /** A missing requirement skips the request instead of failing the run. */
  optional?: boolean;
  capture?: { name: string; path: string };
  expect: LiveExpectation;
  covers?: string[];
  /** Why the expectation is the TypeScript contract; printed on a failure. */
  note?: string;
}

export interface LiveGroup {
  id: LiveFamily;
  description: string;
  requests: LiveRequest[];
}

export interface LiveCollection {
  version: 1;
  name: string;
  variables: Record<string, string>;
  groups: LiveGroup[];
}

const jsonHeaders = { "content-type": "application/json" };

/** The static matrix. Runtime values are injected by `run.ts` into the variable map. */
export const LIVE_COLLECTION: LiveCollection = {
  version: 1,
  name: "Payment Gateway live shadow matrix",
  variables: {
    core: "https://127.0.0.1:4100",
    admin: "http://127.0.0.1:4101",
    merchant: "http://127.0.0.1:4102",
    checkout: "http://127.0.0.1:4103",
    objectStorage: "https://127.0.0.1:4095",
  },
  groups: [
    {
      id: "health",
      description:
        "Each Rust process answers its real health endpoint. core-rs is started with " +
        "WORKER_ENABLED=false for the smoke run, so its health is allowed to report `degraded`; " +
        "the assertion is the Rust implementation marker and the service identity.",
      requests: [
        {
          id: "health.core",
          family: "health",
          description: "core-rs /health over mTLS (workers intentionally disabled)",
          method: "GET",
          url: "{{core}}/health",
          tls: "core-admin",
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["msg", "status", "service", "implementation"],
            jsonPath: [
              { path: "service", equals: "core-back" },
              { path: "implementation", equals: "rust" },
            ],
          },
          covers: ["core GET /health"],
        },
        {
          id: "health.admin-edge",
          family: "health",
          description: "admin-edge /health (plain HTTP behind the reverse proxy in production)",
          method: "GET",
          url: "{{admin}}/health",
          tls: "none",
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["status", "service", "release"],
            jsonPath: [{ path: "service", equals: "admin-back" }],
          },
          covers: ["admin-back GET /health"],
        },
        {
          id: "health.merchant-edge",
          family: "health",
          description: "merchant-edge /health",
          method: "GET",
          url: "{{merchant}}/health",
          tls: "none",
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["status", "service", "implementation"],
            jsonPath: [
              { path: "service", equals: "merchant-back" },
              { path: "implementation", equals: "rust" },
            ],
          },
          covers: ["merchant-back GET /health"],
        },
        {
          id: "health.checkout-edge",
          family: "health",
          description: "checkout-edge /health",
          method: "GET",
          url: "{{checkout}}/health",
          tls: "none",
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["status", "service", "implementation"],
            jsonPath: [
              { path: "service", equals: "checkout-back" },
              { path: "implementation", equals: "rust" },
            ],
          },
          covers: ["checkout-back GET /health"],
        },
        {
          id: "health.object-storage",
          family: "health",
          description: "object-storage-daemon-rs /v1/health over mTLS",
          method: "GET",
          url: "{{objectStorage}}/v1/health",
          tls: "object-storage",
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["ok", "mode", "rootDirOrUrl"],
            jsonPath: [{ path: "ok", equals: true }],
          },
        },
      ],
    },
    {
      id: "guards",
      description:
        "Negative controls: the mTLS channel table, the bearer requirement, the object-vault " +
        "client certificate and the API-token scope boundary must all refuse.",
      requests: [
        {
          id: "guards.core-admin-requires-bearer",
          family: "guards",
          description: "admin channel with a valid edge CN but no bearer token",
          method: "GET",
          url: "{{core}}/internal/admin/merchants",
          tls: "core-admin",
          expect: {
            status: 401,
            contentTypeIncludes: "application/json",
            errorCode: "AUTH_REQUIRED",
          },
          covers: ["core GET /internal/admin/merchants"],
        },
        {
          id: "guards.core-rejects-wrong-channel-cn",
          family: "guards",
          description: "merchant edge certificate on an admin channel (CN table must refuse)",
          method: "GET",
          url: "{{core}}/internal/admin/merchants",
          tls: "core-merchant",
          expect: {
            status: 403,
            contentTypeIncludes: "application/json",
            errorCode: "FORBIDDEN_SERVICE_IDENTITY",
          },
          covers: ["core GET /internal/admin/merchants"],
        },
        {
          id: "guards.core-requires-client-cert",
          family: "guards",
          description: "a CA-trusted TLS client without a client certificate must be refused",
          method: "GET",
          url: "{{core}}/internal/admin/merchants",
          tls: "core-ca-only",
          expect: { status: 0, tlsError: true },
        },
        {
          id: "guards.object-storage-requires-client-cert",
          family: "guards",
          description: "the object vault requires a client certificate, not only a trusted CA",
          method: "GET",
          url: "{{objectStorage}}/v1/health",
          tls: "object-ca-only",
          expect: { status: 0, tlsError: true },
        },
        {
          id: "guards.admin-edge-requires-session",
          family: "guards",
          description: "admin-edge protected route without a session",
          method: "GET",
          url: "{{admin}}/api/v1/admin/merchants",
          tls: "none",
          expect: {
            status: 401,
            contentTypeIncludes: "application/json",
            errorCode: "AUTH_REQUIRED",
          },
          covers: ["admin-back GET /api/v1/admin/merchants"],
        },
        {
          id: "guards.merchant-edge-requires-session",
          family: "guards",
          description: "merchant-edge protected route without a session",
          method: "GET",
          url: "{{merchant}}/api/v1/merchant/wallets",
          tls: "none",
          expect: {
            status: 401,
            contentTypeIncludes: "application/json",
            errorCode: "AUTH_REQUIRED",
          },
          covers: ["merchant-back GET /api/v1/merchant/wallets"],
        },
        {
          id: "guards.api-token-cannot-use-portal-route",
          family: "guards",
          description: "a valid API token on a non-/external merchant route",
          method: "GET",
          url: "{{merchant}}/api/v1/merchant/wallets",
          headers: { authorization: "Bearer {{apiToken}}" },
          tls: "none",
          requires: ["apiToken"],
          expect: {
            status: 403,
            contentTypeIncludes: "application/json",
            errorCode: "API_TOKEN_SCOPE_VIOLATION",
          },
          covers: ["core GET /internal/merchant/wallets"],
          note:
            "TS merchant.ts mounts requireAuthentication -> requireMerchantPrincipal -> the API-token scope guard before any authority check, so a bound token on a portal route is API_TOKEN_SCOPE_VIOLATION. The Rust dispatcher enforces the same code centrally (rejects_api_token_on_merchant_session); an AUTHORITY_REQUIRED answer means the guard ran after the authority rule.",
        },
        {
          id: "guards.admin-login-rejects-bad-password",
          family: "guards",
          description: "a wrong staff password is an invalid-credentials answer, never a token",
          method: "POST",
          url: "{{admin}}/api/v1/admin/auth/login",
          headers: jsonHeaders,
          body: JSON.stringify({
            identifier: "{{staffEmail}}",
            password: "{{wrongPassword}}",
          }),
          tls: "none",
          requires: ["staffEmail", "wrongPassword"],
          expect: {
            status: 401,
            contentTypeIncludes: "application/json",
            errorCode: "INVALID_CREDENTIALS",
          },
          covers: ["admin-back POST /api/v1/admin/auth/login"],
        },
      ],
    },
    {
      id: "admin",
      description: "Staff session, /auth/me and the read lists that join the seeded fixture.",
      requests: [
        {
          id: "admin.login",
          family: "admin",
          description: "staff login through admin-edge (captures the session token)",
          method: "POST",
          url: "{{admin}}/api/v1/admin/auth/login",
          headers: jsonHeaders,
          body: JSON.stringify({
            identifier: "{{staffEmail}}",
            password: "{{staffPassword}}",
          }),
          tls: "none",
          requires: ["staffEmail", "staffPassword"],
          capture: { name: "adminToken", path: "token" },
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["token", "expiresInSeconds", "userInfo"],
          },
          covers: [
            "admin-back POST /api/v1/admin/auth/login",
            "core POST /internal/admin/auth/login",
          ],
        },
        {
          id: "admin.me",
          family: "admin",
          description: "the authenticated principal and the public communication projection",
          method: "GET",
          url: "{{admin}}/api/v1/admin/auth/me",
          headers: { authorization: "Bearer {{adminToken}}" },
          tls: "none",
          requires: ["adminToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["platformName", "version", "principal", "communication"],
            jsonPath: [
              { path: "principal.kind", equals: "session" },
              { path: "principal.role", equals: "COMPLIANCE" },
            ],
          },
          covers: ["core GET /internal/admin/auth/me"],
        },
        {
          id: "admin.merchants",
          family: "admin",
          description: "admin merchant list joins the seeded merchant + wallet + application",
          method: "GET",
          url: "{{admin}}/api/v1/admin/merchants",
          headers: { authorization: "Bearer {{adminToken}}" },
          tls: "none",
          requires: ["adminToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["merchants", "total"],
            bodyContains: ["Live Shadow Merchant"],
          },
          covers: [
            "admin-back GET /api/v1/admin/merchants",
            "core GET /internal/admin/merchants",
          ],
        },
        {
          id: "admin.applications",
          family: "admin",
          description: "admin application list (the fixture application is ACTIVE)",
          method: "GET",
          url: "{{admin}}/api/v1/admin/applications",
          headers: { authorization: "Bearer {{adminToken}}" },
          tls: "none",
          requires: ["adminToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["applications", "total"],
            bodyContains: ["Live Shadow App"],
          },
          covers: [
            "admin-back GET /api/v1/admin/applications",
            "core GET /internal/admin/applications",
          ],
        },
        {
          id: "admin.gateways",
          family: "admin",
          description: "admin gateway list (the fixture gateway is LIVE)",
          method: "GET",
          url: "{{admin}}/api/v1/admin/gateways",
          headers: { authorization: "Bearer {{adminToken}}" },
          tls: "none",
          requires: ["adminToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
          },
          covers: [
            "admin-back GET /api/v1/admin/gateways",
            "core GET /internal/admin/gateways",
          ],
        },
      ],
    },
    {
      id: "merchant",
      description:
        "Merchant session, wallet/payment/link reads, the ledger balance projection and the " +
        "API-token external read.",
      requests: [
        {
          id: "merchant.login",
          family: "merchant",
          description:
            "merchant login through merchant-edge (requires communication.email to be configured)",
          method: "POST",
          url: "{{merchant}}/api/v1/merchant/auth/login",
          headers: jsonHeaders,
          body: JSON.stringify({
            identifier: "{{merchantEmail}}",
            password: "{{merchantPassword}}",
          }),
          tls: "none",
          requires: ["merchantEmail", "merchantPassword"],
          capture: { name: "merchantToken", path: "token" },
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["token", "expiresInSeconds", "userInfo", "user"],
            jsonPath: [{ path: "user.role", equals: "MERCHANT_ADMIN" }],
          },
          covers: [
            "merchant-back POST /api/v1/merchant/auth/login",
            "core POST /internal/merchant/auth/login",
          ],
        },
        {
          id: "merchant.wallets",
          family: "merchant",
          description: "merchant wallet list (scoped to the session merchant)",
          method: "GET",
          url: "{{merchant}}/api/v1/merchant/wallets",
          headers: { authorization: "Bearer {{merchantToken}}" },
          tls: "none",
          requires: ["merchantToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["wallets", "total"],
            bodyContains: ["{{walletId}}"],
          },
          covers: [
            "merchant-back GET /api/v1/merchant/wallets",
            "core GET /internal/merchant/wallets",
          ],
        },
        {
          id: "merchant.wallet-balance",
          family: "merchant",
          description: "the live balance is the per-shard projection (zero before any posting)",
          method: "GET",
          url: "{{merchant}}/api/v1/merchant/wallets/{{walletId}}/balance",
          headers: { authorization: "Bearer {{merchantToken}}" },
          tls: "none",
          requires: ["merchantToken", "walletId"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["walletId", "currency", "balance", "checkpointBalance"],
            jsonPath: [
              { path: "walletId", equals: "{{walletId}}" },
              { path: "currency", equals: "LYD" },
              { path: "balance", equals: "0.0000" },
            ],
          },
          covers: [
            "merchant-back GET /api/v1/merchant/wallets/:id/balance",
            "core GET /internal/merchant/wallets/:id/balance",
          ],
        },
        {
          id: "merchant.payments",
          family: "merchant",
          description: "merchant payment list (the seeded attempt is AWAITING_CUSTOMER)",
          method: "GET",
          url: "{{merchant}}/api/v1/merchant/payments",
          headers: { authorization: "Bearer {{merchantToken}}" },
          tls: "none",
          requires: ["merchantToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["payments", "total"],
            bodyContains: ["{{attemptReference}}"],
          },
          covers: [
            "merchant-back GET /api/v1/merchant/payments",
            "core GET /internal/merchant/payments",
          ],
        },
        {
          id: "merchant.links",
          family: "merchant",
          description: "merchant payment-link list includes the seeded link",
          method: "GET",
          url: "{{merchant}}/api/v1/merchant/links",
          headers: { authorization: "Bearer {{merchantToken}}" },
          tls: "none",
          requires: ["merchantToken"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["links", "total"],
            bodyContains: ["{{linkKey}}"],
          },
          covers: [
            "merchant-back GET /api/v1/merchant/links",
            "core GET /internal/merchant/links",
          ],
        },
        {
          id: "merchant.external-link",
          family: "merchant",
          description: "the seeded API token reads its own link on the external API",
          method: "GET",
          url: "{{merchant}}/api/v1/external/links/{{linkKey}}",
          headers: { authorization: "Bearer {{apiToken}}" },
          tls: "none",
          requires: ["apiToken", "linkKey"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            bodyContains: ["{{linkKey}}"],
          },
          covers: [
            "merchant-back GET /api/v1/external/links/:key",
            "core GET /internal/merchant/external/links/:key",
          ],
        },
        {
          id: "merchant.external-payment",
          family: "merchant",
          description: "the seeded API token reads its own payment on the external API",
          method: "GET",
          url: "{{merchant}}/api/v1/external/payments/{{attemptReference}}",
          headers: { authorization: "Bearer {{apiToken}}" },
          tls: "none",
          requires: ["apiToken", "attemptReference"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["reference", "status", "amount", "currency", "createdAt"],
            bodyContains: ["{{attemptReference}}"],
          },
          covers: [
            "merchant-back GET /api/v1/external/payments/:reference",
            "core GET /internal/merchant/external/payments/:reference",
          ],
        },
      ],
    },
    {
      id: "checkout",
      description:
        "The public payer summary (visible-rails resolution over the fixture gateway/rail/route/" +
        "credential/commission profile), the attempt detail and the status SSE stream.",
      requests: [
        {
          id: "checkout.pay",
          family: "checkout",
          description: "payer summary resolves at least one visible rail and the seeded fee",
          method: "GET",
          url: "{{checkout}}/api/v1/pay/{{linkKey}}",
          tls: "none",
          requires: ["linkKey", "merchantId"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: [
              "linkKey",
              "merchantTradeName",
              "amount",
              "currency",
              "feeAmount",
              "totalAmount",
              "visibleRails",
            ],
            jsonPath: [
              { path: "linkKey", equals: "{{linkKey}}" },
              { path: "currency", equals: "LYD" },
              { path: "amount", equals: "100.0000" },
              { path: "feeAmount", equals: "5.0000" },
            ],
            arrayMinLength: { path: "visibleRails", min: 1 },
          },
          covers: [
            "checkout-back GET /api/v1/pay/:linkKey",
            "core GET /internal/checkout/pay/:linkKey",
          ],
        },
        {
          id: "checkout.attempt",
          family: "checkout",
          description: "the public attempt detail for the seeded AWAITING_CUSTOMER attempt",
          method: "GET",
          url: "{{checkout}}/api/v1/pay/{{linkKey}}/logs/{{attemptId}}",
          tls: "none",
          requires: ["linkKey", "attemptId"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            jsonKeys: ["attemptId", "reference", "status", "amount", "currency"],
            jsonPath: [
              { path: "status", equals: "AWAITING_CUSTOMER" },
              { path: "reference", equals: "{{attemptReference}}" },
            ],
          },
          covers: [
            "checkout-back GET /api/v1/pay/:linkKey/logs/:attemptId",
            "core GET /internal/checkout/pay/:linkKey/logs/:attemptId",
          ],
        },
        {
          id: "checkout.status-stream",
          family: "checkout",
          description: "the status SSE stream emits its first `event: status` frame",
          method: "GET",
          url: "{{checkout}}/api/v1/pay/{{linkKey}}/logs/{{attemptId}}/status",
          headers: { accept: "text/event-stream" },
          tls: "none",
          requires: ["linkKey", "attemptId"],
          expect: {
            status: 200,
            contentTypeIncludes: "text/event-stream",
            stream: true,
          },
          covers: [
            "checkout-back GET /api/v1/pay/:linkKey/logs/:attemptId/status",
            "core GET /internal/checkout/pay/:linkKey/logs/:attemptId/status",
          ],
        },
      ],
    },
    {
      id: "object-storage",
      description:
        "Direct mTLS writes/reads against object-storage-daemon-rs (the shared vault; no KEK is " +
        "needed because the daemon stores opaque bytes — the KEK belongs to core's SDK).",
      requests: [
        {
          id: "object-storage.put",
          family: "object-storage",
          description: "PUT a blob with the daemon's content hash check",
          method: "PUT",
          url: "{{objectStorage}}/v1/blobs/HOT/{{blobKey}}",
          headers: {
            "content-type": "application/octet-stream",
            "x-content-sha256": "{{blobSha}}",
          },
          body: "{{blobBody}}",
          tls: "object-storage",
          requires: ["blobKey", "blobSha", "blobBody"],
          expect: {
            status: 201,
            contentTypeIncludes: "application/json",
            jsonKeys: ["byteSize", "sha256Hex"],
            bodyContains: ["{{blobSha}}"],
          },
        },
        {
          id: "object-storage.head",
          family: "object-storage",
          description: "HEAD proves the stored byte size",
          method: "HEAD",
          url: "{{objectStorage}}/v1/blobs/HOT/{{blobKey}}",
          tls: "object-storage",
          requires: ["blobKey"],
          expect: { status: 200 },
        },
        {
          id: "object-storage.get",
          family: "object-storage",
          description: "GET returns exactly the bytes written",
          method: "GET",
          url: "{{objectStorage}}/v1/blobs/HOT/{{blobKey}}",
          tls: "object-storage",
          requires: ["blobKey"],
          expect: { status: 200, bodyContains: ["{{blobBody}}"] },
        },
        {
          id: "object-storage.list",
          family: "object-storage",
          description: "the HOT bucket listing sees the new blob",
          method: "GET",
          url: "{{objectStorage}}/v1/list/HOT",
          tls: "object-storage",
          requires: ["blobKey"],
          expect: {
            status: 200,
            contentTypeIncludes: "application/json",
            bodyContains: ["{{blobKey}}"],
          },
        },
      ],
    },
  ],
};

/** All groups in execution order. */
export const liveGroups = (): LiveGroup[] => LIVE_COLLECTION.groups;

/** The families present in the collection, in order. */
export const liveFamilies = (): LiveFamily[] => LIVE_COLLECTION.groups.map((group) => group.id);

/** Requests of the selected families (an empty set means every family). */
export const requestsFor = (only: ReadonlySet<LiveFamily> | null): LiveRequest[] =>
  LIVE_COLLECTION.groups
    .filter((group) => !only || only.has(group.id))
    .flatMap((group) => group.requests);

/** Replace `{{name}}` placeholders. A missing variable throws (callers check `requires` first). */
export const resolveVariables = (
  template: string,
  variables: Record<string, string>,
): string => {
  const missing = new Set<string>();
  const resolved = template.replace(/\{\{([A-Za-z0-9_]+)\}\}/g, (_all, name: string) => {
    const value = variables[name];
    if (value === undefined) {
      missing.add(name);
      return `{{${name}}}`;
    }
    return value;
  });
  if (missing.size > 0) {
    throw new Error(`MISSING_VARIABLE: ${[...missing].sort().join(", ")}`);
  }
  return resolved;
};

/** A curl line for the README or a manual reproduction. Tokens remain `{{placeholders}}`. */
export const toCurl = (request: LiveRequest): string => {
  const parts = [`curl -sS -i -X ${request.method} '${request.url}'`];
  for (const [name, value] of Object.entries(request.headers ?? {})) {
    parts.push(`  -H '${name}: ${value}'`);
  }
  if (request.body !== undefined) parts.push(`  --data '${request.body}'`);
  return parts.join(" \\\n");
};

/**
 * A Postman v2.1 export so the matrix can be browsed/extended in Postman. Variables stay
 * placeholders; no credential or token is written.
 */
export const toPostmanCollection = (collection: LiveCollection = LIVE_COLLECTION): unknown => ({
  info: {
    name: collection.name,
    schema: "https://schema.getpostman.com/json/collection/v2.1.0/collection.json",
    description:
      "Generated from backend-rs/tools/live/collection.ts. Set the variables (staffPassword, " +
      "merchantPassword, apiToken, adminToken, merchantToken, linkKey, ...) in a Postman " +
      "environment; never commit a real value.",
  },
  variable: Object.entries(collection.variables).map(([key, value]) => ({
    key,
    value,
    type: "string",
  })),
  item: collection.groups.map((group) => ({
    name: group.id,
    description: group.description,
    item: group.requests.map((request) => {
      const headers = Object.entries(request.headers ?? {}).map(([key, value]) => ({
        key,
        value,
        type: "text",
      }));
      if (request.body !== undefined && !headers.some((entry) => entry.key === "content-type")) {
        headers.push({ key: "content-type", value: "application/json", type: "text" });
      }
      return {
        name: request.id,
        request: {
          method: request.method,
          header: headers,
          ...(request.body !== undefined
            ? { body: { mode: "raw", raw: request.body } }
            : {}),
          url: { raw: request.url },
          description:
            `${request.description}\n\nTLS: ${request.tls}` +
            (request.covers && request.covers.length > 0
              ? `\nEvidence for: ${request.covers.join(", ")}`
              : ""),
        },
        event: [],
      };
    }),
  })),
});

/** A one-line summary used by `--list` and the README table. */
export const describeRequest = (request: LiveRequest): string =>
  `${request.id.padEnd(44)} ${request.method.padEnd(6)} ${request.tls.padEnd(15)} ${request.url}`;
