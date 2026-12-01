import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";
import {
  AUTHORITY_ALIASES,
  normalizeAuthorities,
  resolveRouteRequirement,
} from "@/utils/routeAuthorities";

const REPO_ROOT = resolve(process.cwd(), "..");
const RUST_ADMIN_AUTH = readFileSync(
  join(REPO_ROOT, "backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs"),
  "utf8",
);
const RUST_MERCHANT_AUTH = readFileSync(
  join(REPO_ROOT, "backend-rs/crates/pg-domain-auth/src/authorities.rs"),
  "utf8",
);

describe("admin UI authority projection", () => {
  test("Rust ADMIN_UI_PROJECTION keeps portal keys expected by admin-front routes", () => {
    expect(RUST_ADMIN_AUTH).toContain(`("gateway:write", &["gateways.edit"])`);
    expect(RUST_ADMIN_AUTH).toMatch(
      /\(\s*"compliance:read",\s*&\[\s*"aml\.read_confidential",\s*"aml\.review",\s*"reports\.draft"\s*\],?\s*\)/,
    );
    expect(RUST_ADMIN_AUTH).toContain(`("aml:read", &["aml.review"])`);
    expect(RUST_ADMIN_AUTH).not.toContain(`("aml:read", &["aml.read_confidential"`);
    expect(RUST_ADMIN_AUTH).toMatch(
      /\(\s*"approval:check",\s*&\[\s*"approvals\.approve",\s*"approvals\.reject",\s*"users_admin\.propose",?\s*\],?\s*\)/,
    );
    expect(RUST_ADMIN_AUTH).toContain(`("finance:read", &["profit.read", "liquidity.read"])`);
  });

  test("admin-front normalizes backend colon authorities to portal keys", () => {
    const normalized = normalizeAuthorities(["gateway:write", "settings:read", "aml:read"]);
    expect(normalized).toContain("gateway:write");
    expect(normalized).toContain("gateways.edit");
    expect(normalized).toContain("settings.read");
    expect(normalized).toContain("aml.review");
    expect(normalized).not.toContain("aml.read_confidential");
    expect(AUTHORITY_ALIASES["compliance:read"]).toBeUndefined();
    expect(resolveRouteRequirement("Gateways")).toEqual({
      allowed: true,
      authorities: ["gateways.edit"],
    });
  });

  test("admin-front route guard denies unknown routes by default", () => {
    expect(resolveRouteRequirement("NonExistentRoute")).toEqual({
      allowed: false,
      authorities: [],
    });
  });
});

describe("merchant UI authority projection", () => {
  test("Rust MERCHANT_UI_PROJECTION covers merchant:write, merchant:read, and link:write", () => {
    for (const key of [
      "wallets.read",
      "links.create",
      "links.cancel",
      "payments.read",
      "cashout.request",
      "tokens.create",
      "credentials.manage",
      "users.manage",
      "applications.edit_descriptive",
    ]) {
      expect(RUST_MERCHANT_AUTH, key).toContain(`"${key}"`);
    }
    expect(RUST_MERCHANT_AUTH).toContain(`("merchant:read", UI_MERCHANT_READ)`);
    expect(RUST_MERCHANT_AUTH).toContain(`("merchant:write", UI_MERCHANT_WRITE)`);
    expect(RUST_MERCHANT_AUTH).toContain(`("link:write", UI_LINK_WRITE)`);
  });
});
