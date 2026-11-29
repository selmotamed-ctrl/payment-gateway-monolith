import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import express, { type NextFunction, type Request, type Response } from "express";
import {
  requireMerchantPrincipal,
  requireMerchantScope,
  requireMfa,
  requireSensitiveMfa,
  type Principal,
} from "../../api/middleware/authDoubleCheck";
import { ApiError, isApiError, toErrorEnvelope } from "../../lib/error";
import { panGuardMiddleware } from "../../lib/security/panGuard";
import {
  isPanValue,
  luhnValid,
  panFieldName,
  redactPanText,
  redactPanValue,
} from "../../lib/security/redact";
import { assertNoPan, scanForPan } from "../../lib/security/panGuard";

const merchant = (merchantId: string | null): Principal => ({
  kind: "session",
  userId: `user-${merchantId ?? "unbound"}`,
  role: "MERCHANT_ADMIN",
  merchantId,
  applicationId: null,
  authorities: ["merchant:read", "merchant:write"],
  scopes: ["merchant:read", "merchant:write"],
  tokenId: null,
  sessionId: "session",
  sessionChannel: "merchant",
});

const staff: Principal = {
  kind: "session",
  userId: "staff-1",
  role: "COMPLIANCE",
  merchantId: null,
  applicationId: null,
  authorities: ["*"],
  scopes: ["*"],
  tokenId: null,
  sessionId: "session",
  sessionChannel: "admin",
};

const apiToken: Principal = {
  kind: "apiToken",
  userId: null,
  role: "MERCHANT_API",
  merchantId: "merchant-a",
  applicationId: "app-1",
  authorities: ["link:write"],
  scopes: ["link:write"],
  tokenId: "token-1",
  sessionId: null,
};

const requestFor = (principal: Principal, path = "/internal/merchant/payments"): Request =>
  ({ principal, path }) as unknown as Request;

const codeOf = (fn: () => unknown): string | undefined => {
  try {
    fn();
  } catch (error) {
    return (error as { code?: string }).code;
  }
  return undefined;
};

const runGuard = (
  guard: (request: Request, response: Response, next: NextFunction) => void,
  principal: Principal,
  path = "/internal/merchant/payments",
): unknown => {
  let outcome: unknown = "passed";
  guard(requestFor(principal, path), {} as Response, ((error?: unknown) => {
    outcome = error ?? "passed";
  }) as NextFunction);
  return outcome;
};

describe("S-SEC-02 merchant scope fails closed", () => {
  test("an unbound merchant principal answers MERCHANT_SCOPE_REQUIRED", () => {
    const outcome = runGuard(requireMerchantPrincipal, merchant(null)) as { code?: string };
    expect(outcome.code).toBe("MERCHANT_SCOPE_REQUIRED");
    expect(codeOf(() => requireMerchantScope(requestFor(merchant(null)), null))).toBe("MERCHANT_SCOPE_REQUIRED");
    // Even with a resource id: an unbound principal can never be scoped to it.
    expect(codeOf(() => requireMerchantScope(requestFor(merchant(null)), "merchant-b"))).toBe(
      "MERCHANT_SCOPE_REQUIRED",
    );
    expect(codeOf(() => requireMerchantScope(requestFor({ ...apiToken, merchantId: null }), null))).toBe(
      "MERCHANT_SCOPE_REQUIRED",
    );
  });

  test("IDOR matrix: merchant A can never read merchant B's resources", () => {
    const resources = [
      "wallet",
      "wallet-statement",
      "payment",
      "payment-link",
      "cash-out",
      "dispute",
      "dispute-attachment",
      "access-token",
      "webhook-endpoint",
      "webhook-delivery",
      "merchant-user",
      "pos-terminal",
      "credential-set",
      "report-spec",
    ];
    for (const resource of resources) {
      expect(
        codeOf(() => requireMerchantScope(requestFor(merchant("merchant-a")), "merchant-b")),
        `${resource}: A must not be scoped to B`,
      ).toBe("MERCHANT_SCOPE_VIOLATION");
      expect(
        codeOf(() => requireMerchantScope(requestFor(merchant("merchant-a")), "merchant-a")),
        `${resource}: A must reach its own resource`,
      ).toBeUndefined();
    }
    // API tokens use the token wording but the same refusal.
    expect(codeOf(() => requireMerchantScope(requestFor(apiToken), "merchant-b"))).toBe(
      "MERCHANT_SCOPE_VIOLATION",
    );
    // Staff are not tenant-scoped by this helper (their authority is the control).
    expect(codeOf(() => requireMerchantScope(requestFor(staff), "merchant-b"))).toBeUndefined();
  });

  test("the merchant router guard still refuses staff principals", () => {
    const outcome = runGuard(requireMerchantPrincipal, staff) as { code?: string };
    expect(outcome.code).toBe("MERCHANT_PRINCIPAL_REQUIRED");
  });
});

describe("S-SEC-04 MFA claim re-check", () => {
  test("an mfa:false session is refused with MFA_REQUIRED when the user requires MFA", () => {
    const preMfa = { ...staff, mfa: false, mfaRequired: true };
    const outcome = runGuard(requireMfa, preMfa) as { code?: string; statusCode?: number };
    expect(outcome.code).toBe("MFA_REQUIRED");
    expect(outcome.statusCode).toBe(403);
  });

  test("an mfa:true session passes, and so does a user who does not require MFA", () => {
    expect(runGuard(requireMfa, { ...staff, mfa: true, mfaRequired: true })).toBe("passed");
    expect(runGuard(requireMfa, { ...staff, mfa: false, mfaRequired: false })).toBe("passed");
    expect(runGuard(requireMfa, staff)).toBe("passed");
  });

  test("API tokens have no second factor and cannot reach the sensitive routes anyway", () => {
    expect(runGuard(requireMfa, { ...apiToken, mfa: false, mfaRequired: true })).toBe("passed");
  });

  test("merchant MFA applies only to the sensitive families", () => {
    const preMfa = { ...merchant("merchant-a"), mfa: false, mfaRequired: true };
    for (const path of [
      "/internal/merchant/cashouts",
      "/internal/merchant/tokens/abc/ips",
      "/internal/merchant/webhooks/endpoints",
      "/internal/merchant/users/abc",
      "/internal/merchant/onboarding/join-request",
    ]) {
      const outcome = runGuard(requireSensitiveMfa, preMfa, path) as { code?: string };
      expect(outcome.code, path).toBe("MFA_REQUIRED");
    }
    expect(runGuard(requireSensitiveMfa, preMfa, "/internal/merchant/payments")).toBe("passed");
  });
});

describe("S-SEC-07 PAN scanner and redaction", () => {
  test("Luhn and candidate detection", () => {
    for (const pan of ["4111111111111111", "5500005555555559", "378282246310005", "4222222222222"]) {
      expect(luhnValid(pan)).toBe(true);
      expect(isPanValue(pan)).toBe(true);
    }
    expect(luhnValid("4111111111111112")).toBe(false);
    expect(isPanValue("4111 1111 1111 1111")).toBe(true);
    expect(isPanValue("411111111111")).toBe(false);
  });

  test("field names and nested values", () => {
    expect(panFieldName("card_number")).toBe(true);
    expect(panFieldName("cardNumber")).toBe(true);
    expect(panFieldName("cvv2")).toBe(true);
    expect(panFieldName("company")).toBe(false);
    expect(scanForPan({ customer: { cardNumber: "4111111111111111" } })?.path).toBe(
      "$.customer.cardNumber",
    );
    expect(scanForPan({ nested: [{ note: "4111 1111 1111 1111" }] })?.path).toBe("$.nested[0].note");
    expect(scanForPan({ amount: "10.0000" })).toBeNull();
  });

  test("the guard is scoped to payer and merchant paths", () => {
    expect(() => assertNoPan("/internal/checkout/pay", { pan: "4111111111111111" })).toThrow();
    expect(() => assertNoPan("/internal/merchant/links", { pan: "4111111111111111" })).toThrow();
    expect(() => assertNoPan("/internal/admin/report-engine/specs", { pan: "4111111111111111" })).not.toThrow();
  });

  test("text and JSON redaction never echo card data", () => {
    const text = redactPanText("pan=4111111111111111 ref=INV-2026-0001");
    expect(text).not.toContain("4111111111111111");
    expect(text).toContain("[REDACTED_PAN]");
    const value = redactPanValue({ cvv: "123", note: "4111 1111 1111 1111", ok: "INV" });
    expect(value).toEqual({ cvv: "[REDACTED]", note: "[REDACTED_PAN]", ok: "INV" });
  });
});

describe("S-SEC-07 middleware integration", () => {
  const app = express();
  app.use(express.json());
  app.use(panGuardMiddleware);
  app.post("/internal/checkout/pay", (_request, response) => {
    response.json({ ok: true });
  });
  app.post("/internal/admin/report-engine/specs", (_request, response) => {
    response.json({ ok: true });
  });
  app.use((error: unknown, _request: Request, response: Response, _next: NextFunction) => {
    response.status(isApiError(error) ? error.statusCode : 500).json(toErrorEnvelope(error));
  });
  let server: ReturnType<typeof app.listen>;
  let base = "";
  beforeAll(() => {
    server = app.listen(0);
    const address = server.address();
    base = `http://127.0.0.1:${typeof address === "object" && address ? address.port : 0}`;
  });
  afterAll(() => server.close());

  const call = async (path: string, body: unknown) => {
    const response = await fetch(`${base}${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    return { status: response.status, body: (await response.json()) as Record<string, unknown> };
  };

  test("a Luhn-valid PAN or a cvv answer 400 PAN_NOT_ACCEPTED", async () => {
    const pan = await call("/internal/checkout/pay", { pan: "4111111111111111" });
    expect(pan.status).toBe(400);
    expect(pan.body.code).toBe("PAN_NOT_ACCEPTED");
    const cvv = await call("/internal/checkout/pay", { order: { cvv: "123" } });
    expect(cvv.body.code).toBe("PAN_NOT_ACCEPTED");
  });

  test("ordinary payer bodies pass and admin routes are not scanned", async () => {
    expect((await call("/internal/checkout/pay", { amount: "10.0000" })).status).toBe(200);
    expect((await call("/internal/admin/report-engine/specs", { pan: "4111111111111111" })).status).toBe(200);
  });
});

describe("error envelopes redact card data", () => {
  test("message and details", () => {
    const envelope = toErrorEnvelope(
      new ApiError(400, "INVALID_BODY", "card 4111111111111111 refused", { cvv: "123" }),
    );
    expect(envelope.message).not.toContain("4111111111111111");
    expect(envelope.message).toContain("[REDACTED_PAN]");
    expect(envelope.details).toEqual({ cvv: "[REDACTED]" });
  });
});
