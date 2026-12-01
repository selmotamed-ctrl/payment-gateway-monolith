/**
 * S-SEC-08: the application redirect allowlist is enforced on link creation and
 * on the checkout summary. Unit coverage of the shared host comparison; the
 * route-level test lives in `merchant-app-scope-escalation.test.ts`.
 */
import { describe, expect, test } from "bun:test";
import {
  allowedRedirectUrl,
  isRedirectDomainAllowed,
  normalizeRedirectDomain,
  redirectHostname,
} from "../lib/redirectAllowlist";

describe("redirect allowlist matching", () => {
  test("a bare hostname, an https origin and an http localhost entry all match their host", () => {
    expect(isRedirectDomainAllowed("https://shop.example.com/thanks", ["shop.example.com"])).toBe(true);
    expect(isRedirectDomainAllowed("https://shop.example.com", ["https://shop.example.com"])).toBe(true);
    expect(isRedirectDomainAllowed("http://localhost:3000/return", ["localhost"])).toBe(true);
    expect(isRedirectDomainAllowed("https://Shop.Example.COM/x", ["SHOP.EXAMPLE.COM"])).toBe(true);
  });

  test("the host must match exactly; subdomains, wildcards and lookalikes do not", () => {
    expect(isRedirectDomainAllowed("https://pay.shop.example.com/x", ["shop.example.com"])).toBe(false);
    expect(isRedirectDomainAllowed("https://shop.example.com.evil.test/x", ["shop.example.com"])).toBe(false);
    expect(isRedirectDomainAllowed("https://shop.example.com/x", ["*.example.com"])).toBe(false);
    expect(isRedirectDomainAllowed("https://shop.example.com/x", ["*"])).toBe(false);
  });

  test("an empty or unusable allowlist fails closed", () => {
    expect(isRedirectDomainAllowed("https://shop.example.com/x", [])).toBe(false);
    expect(isRedirectDomainAllowed("https://shop.example.com/x", null)).toBe(false);
    expect(isRedirectDomainAllowed("https://shop.example.com/x", ["not a host"])).toBe(false);
  });

  test("only absolute http(s) URLs without credentials are redirect targets", () => {
    expect(isRedirectDomainAllowed("javascript:alert(1)", ["shop.example.com"])).toBe(false);
    expect(isRedirectDomainAllowed("/relative", ["shop.example.com"])).toBe(false);
    expect(isRedirectDomainAllowed("https://user:pass@shop.example.com/x", ["shop.example.com"])).toBe(false);
    expect(isRedirectDomainAllowed("https://shop.example.com/x", ["shop.example.com"])).toBe(true);
    expect(redirectHostname("https://shop.example.com/x")).toBe("shop.example.com");
    expect(redirectHostname("")).toBeNull();
  });

  test("the checkout helper returns the URL only when it is allowed", () => {
    expect(allowedRedirectUrl("https://shop.example.com/thanks", ["shop.example.com"])).toBe("https://shop.example.com/thanks");
    expect(allowedRedirectUrl("https://evil.test/thanks", ["shop.example.com"])).toBeNull();
    expect(allowedRedirectUrl(null, ["shop.example.com"])).toBeNull();
  });

  test("admin normalisation remains strict (https origin or bare hostname)", () => {
    expect(normalizeRedirectDomain("Shop.Example.LY")).toBe("shop.example.ly");
    expect(normalizeRedirectDomain("https://Shop.Example.ly")).toBe("https://shop.example.ly");
    expect(() => normalizeRedirectDomain("http://shop.example.ly")).toThrow(/https origin/);
    expect(() => normalizeRedirectDomain("https://shop.example.ly/path")).toThrow(/https origin/);
  });
});
