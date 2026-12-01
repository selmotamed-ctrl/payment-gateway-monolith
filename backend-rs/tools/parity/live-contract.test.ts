import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { requestsFor, type LiveFamily } from "../live/collection";

const REPO_ROOT = path.resolve(import.meta.dir, "../../..");

const read = (relative: string): string =>
  fs.readFileSync(path.join(REPO_ROOT, relative), "utf8");

describe("live shadow API-token contract", () => {
  test("a valid API token on a merchant portal route expects API_TOKEN_SCOPE_VIOLATION", () => {
    const request = requestsFor(new Set<LiveFamily>(["guards"])).find(
      (entry) => entry.id === "guards.api-token-cannot-use-portal-route",
    );
    expect(request).toBeDefined();
    expect(request?.expect.status).toBe(403);
    expect(request?.expect.errorCode).toBe("API_TOKEN_SCOPE_VIOLATION");
    expect(request?.covers).toContain("core GET /internal/merchant/wallets");
  });

  test("the matrix covers the merchant external payment read", () => {
    const ids = new Set(requestsFor(null).map((entry) => entry.id));
    expect(ids.has("merchant.external-payment")).toBe(true);
    expect(ids.has("merchant.external-link")).toBe(true);
  });

  test("the TypeScript spec answers the scope code before any authority check", () => {
    const merchant = read("core-back/api/internal/merchant.ts");
    // The middleware order is the contract: authentication, merchant principal, sensitive MFA,
    // then the API-token scope refusal, before the report router and any handler authority check.
    const auth = merchant.indexOf("router.use(requireAuthentication)");
    const principal = merchant.indexOf("router.use(requireMerchantPrincipal)");
    const scope = merchant.indexOf('"API_TOKEN_SCOPE_VIOLATION"');
    expect(auth).toBeGreaterThan(-1);
    expect(principal).toBeGreaterThan(auth);
    expect(scope).toBeGreaterThan(principal);
  });

  test("the Rust core enforces the same refusal centrally", () => {
    const routes = read("backend-rs/bins/core-rs/src/routes/mod.rs");
    expect(routes).toContain("rejects_api_token_on_merchant_session");
    expect(routes).toContain('"API_TOKEN_SCOPE_VIOLATION"');
    // It must run before the authority check, otherwise the answer becomes AUTHORITY_REQUIRED.
    const refusal = routes.indexOf("rejects_api_token_on_merchant_session(");
    const authorities = routes.indexOf("require_authorities(", refusal);
    expect(refusal).toBeGreaterThan(-1);
    expect(authorities).toBeGreaterThan(refusal);
  });
});
