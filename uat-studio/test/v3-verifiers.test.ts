import { afterAll, beforeAll, beforeEach, describe, expect, test } from "bun:test";
import { createReadOnlyClients } from "../server/product-client.ts";
import type { VerifierContext } from "../server/verifiers/support.ts";
import { runV3Verifier, V3_VERIFIER_IDS } from "../server/verifiers/v3-registry.ts";
import { V3_VERIFIER_SPECS } from "../catalog/verifiers-v3.ts";
import { ALL_VERIFIER_SPECS } from "../catalog/verifiers.ts";

const REFERENCE = "PA-V3TEST-25-0001";
const ATTEMPT_ID = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const DEV_MERCHANT_ID = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const LAB_MERCHANT_ID = "0192f6a0-1111-7111-8111-111111111111";
const LINK_ID = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const JOURNAL_ID = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const ENTRY_KEYS = [
  "UAT_ADMIN_API",
  "UAT_MERCHANT_API",
  "UAT_CHECKOUT_API",
  "UAT_FAKE_RAILS_PORTAL_URL",
  "UAT_VERIFIER_PASSWORD",
] as const;

const savedEnv: Partial<Record<(typeof ENTRY_KEYS)[number], string | undefined>> = {};

interface StubState {
  checkoutHealthy: boolean;
  fakeRailsHealthy: boolean;
  backupHealthy: boolean;
  storageHealthy: boolean;
  authMeWorks: boolean;
  demoSeeded: boolean;
  devSandboxSeeded: boolean;
  devMerchantScoped: boolean;
  devUserPresent: boolean;
  paymentPresent: boolean;
  paymentBadJournal: boolean;
  dashboardOk: boolean;
  invariantOk: boolean;
}

const state: StubState = {
  checkoutHealthy: true,
  fakeRailsHealthy: true,
  backupHealthy: true,
  storageHealthy: true,
  authMeWorks: true,
  demoSeeded: true,
  devSandboxSeeded: false,
  devMerchantScoped: false,
  devUserPresent: true,
  paymentPresent: true,
  paymentBadJournal: false,
  dashboardOk: true,
  invariantOk: true,
};

function resetState(): void {
  state.checkoutHealthy = true;
  state.fakeRailsHealthy = true;
  state.backupHealthy = true;
  state.storageHealthy = true;
  state.authMeWorks = true;
  state.demoSeeded = true;
  state.devSandboxSeeded = false;
  state.devMerchantScoped = false;
  state.devUserPresent = true;
  state.paymentPresent = true;
  state.paymentBadJournal = false;
  state.dashboardOk = true;
  state.invariantOk = true;
}

function json(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json" },
  });
}

let adminStub: ReturnType<typeof Bun.serve>;
let merchantStub: ReturnType<typeof Bun.serve>;
let checkoutStub: ReturnType<typeof Bun.serve>;
let portalStub: ReturnType<typeof Bun.serve>;

function adminHandler(req: Request): Response {
  const url = new URL(req.url);
  const path = url.pathname;
  if (path === "/health") {
    return json({ status: "ok", service: "admin-back" });
  }
  if (path === "/api/v1/admin/auth/login" && req.method === "POST") {
    return json({ token: "stub-token" });
  }
  if (path === "/api/v1/admin/auth/me") {
    if (!state.authMeWorks) return json({ code: "INTERNAL", message: "session unavailable" }, 500);
    return json({
      platformName: "Payment Gateway",
      principal: { kind: "SESSION", role: "OPERATOR" },
      communication: null,
      suspended: false,
      version: "stub",
    });
  }
  if (path === "/api/v1/admin/sandbox/overview") {
    return json({
      plane: "SANDBOX",
      reference: { ready: true },
      fakeRails: { ok: true },
    });
  }
  if (path === "/api/v1/admin/object-storage/summary") {
    return json({
      health: { ok: state.storageHealthy, mode: "REMOTE_MTLS" },
      totalObjects: 1,
    });
  }
  if (path === "/api/v1/admin/system/backups/overview") {
    return json({
      configured: true,
      daemonReachable: state.backupHealthy,
      healthy: state.backupHealthy,
      walArchiveHealthy: state.backupHealthy,
    });
  }
  if (path === "/api/v1/admin/users" && req.method === "GET") {
    const users = state.devUserPresent
      ? [
          {
            id: "dev-user-1",
            email: "dev-merchant@payment-gateway.local",
            merchantId: DEV_MERCHANT_ID,
            role: "MERCHANT_ADMIN",
          },
        ]
      : [];
    return json({ users, total: users.length });
  }
  if (path === "/api/v1/admin/users/dev-user-1" && req.method === "GET") {
    if (!state.devUserPresent) return json({ code: "USER_NOT_FOUND" }, 404);
    return json({
      user: {
        id: "dev-user-1",
        email: "dev-merchant@payment-gateway.local",
        merchantId: DEV_MERCHANT_ID,
        appScopeIds: state.devMerchantScoped ? ["live-app-1"] : [],
      },
    });
  }
  if (path === "/api/v1/admin/sandbox/merchants" && req.method === "GET") {
    const merchants: Array<Record<string, unknown>> = [];
    if (state.devSandboxSeeded) {
      merchants.push({ id: DEV_MERCHANT_ID, tradeName: "Sandbox Merchant dddddddd", legalName: "Sandbox Merchant dddddddd", status: "ACTIVE" });
    }
    if (state.demoSeeded) {
      merchants.push({ id: LAB_MERCHANT_ID, tradeName: "Sandbox Merchant 0192f6a0", legalName: "Sandbox Merchant 0192f6a0", status: "ACTIVE" });
    }
    return json({ merchants, total: merchants.length, page: 1, pageSize: 200 });
  }
  if (path.startsWith("/api/v1/admin/sandbox/merchants/") && path.endsWith("/overview")) {
    const merchantId = decodeURIComponent(path.split("/").at(-2) ?? "");
    const seeded =
      merchantId === DEV_MERCHANT_ID
        ? state.devSandboxSeeded
        : merchantId === LAB_MERCHANT_ID
          ? state.demoSeeded
          : false;
    return json({
      merchantId,
      counts: {
        wallets: seeded ? 1 : 0,
        applications: seeded ? 1 : 0,
        links: seeded ? 3 : 0,
        attempts: 0,
        cashouts: 0,
        disputes: 0,
      },
      wallets: seeded
        ? [{ id: "wallet-1", name: "Sandbox Primary LYD Wallet", currency: "LYD", status: "ACTIVE", availableBalance: "5000.0000" }]
        : [],
      syncAudits: [],
    });
  }
  if (path === "/api/v1/admin/stats/overview") {
    if (!state.dashboardOk) return json({ code: "INTERNAL" }, 500);
    return json({
      attemptsTotal: 10,
      grossVolume: "250.0000",
      unknownBacklog: 0,
      merchantsActive: 2,
      approvalPending: 0,
      operatorOpen: 1,
      routeHealth: { healthy: 20, degraded: 0, openBreaker: 0, forced: 0, conflicts: 0 },
    });
  }
  if (path === "/api/v1/admin/finance/invariant-check") {
    return json({
      ok: state.invariantOk,
      drift: state.invariantOk ? "0.0000" : "1.0000",
      leftSide: state.invariantOk ? "100.0000" : "101.0000",
      rightSide: "100.0000",
    });
  }
  if (path === "/api/v1/admin/sandbox/mirror/transactions") {
    const search = url.searchParams.get("search");
    const linkId = url.searchParams.get("linkId");
    if (linkId !== null) {
      return json({
        transactions: linkId === LINK_ID && state.paymentPresent ? [{ id: ATTEMPT_ID, reference: REFERENCE }] : [],
        total: linkId === LINK_ID && state.paymentPresent ? 1 : 0,
      });
    }
    if (search !== null) {
      if (search === REFERENCE && state.paymentPresent) {
        return json({
          transactions: [
            {
              id: ATTEMPT_ID,
              reference: REFERENCE,
              status: "SUCCEEDED",
              requestedAmount: "25.0000",
              currency: "LYD",
              ledgerEntryId: JOURNAL_ID,
              linkId: LINK_ID,
            },
          ],
          total: 1,
        });
      }
      return json({ transactions: [], total: 0 });
    }
    return json({ transactions: [], total: 0 });
  }
  if (path === `/api/v1/admin/sandbox/mirror/attempts/${ATTEMPT_ID}`) {
    if (!state.paymentPresent) return json({ code: "NOT_FOUND" }, 404);
    return json({
      attempt: {
        id: ATTEMPT_ID,
        reference: REFERENCE,
        status: "SUCCEEDED",
        requestedAmount: "25.0000",
        currency: "LYD",
        ledgerEntryId: JOURNAL_ID,
        linkId: LINK_ID,
      },
      attemptGroup: { successCount: 1 },
    });
  }
  if (path === "/api/v1/admin/sandbox/mirror/finance/journal-entries") {
    if (!state.paymentPresent) return json({ journalEntries: [], total: 0 });
    return json({
      journalEntries: [
        {
          id: JOURNAL_ID,
          refId: ATTEMPT_ID,
          balanced: true,
          totalDebit: "25.3000",
          totalCredit: "25.3000",
        },
      ],
      total: 1,
    });
  }
  if (path === `/api/v1/admin/sandbox/mirror/finance/journal-entries/${JOURNAL_ID}`) {
    if (!state.paymentPresent) return json({ code: "NOT_FOUND" }, 404);
    const lines = [
      { direction: "DEBIT", amount: "25.0000", glAccount: { accountType: "GATEWAY_CLEARING" } },
      { direction: "DEBIT", amount: "0.3000", glAccount: { accountType: "GATEWAY_FEE_EXPENSE" } },
      { direction: "CREDIT", amount: "24.2500", glAccount: { accountType: "MERCHANT_WALLET" } },
      { direction: "CREDIT", amount: "0.7500", glAccount: { accountType: "PLATFORM_INCOME" } },
      { direction: "CREDIT", amount: "0.3000", glAccount: { accountType: "GATEWAY_FEE_ACCRUAL" } },
    ];
    if (state.paymentBadJournal) {
      lines[2] = { direction: "CREDIT", amount: "25.0000", glAccount: { accountType: "MERCHANT_WALLET" } };
    }
    return json({
      id: JOURNAL_ID,
      refId: ATTEMPT_ID,
      description: "Platform-held confirmation with gateway fee accrual",
      balanced: !state.paymentBadJournal,
      totalDebit: "25.3000",
      totalCredit: "25.3000",
      lines,
    });
  }
  if (path === "/api/v1/admin/sandbox/fake-rails/transactions") {
    const reference = url.searchParams.get("reference");
    if (!state.paymentPresent || reference !== REFERENCE) {
      return json({ plane: "SANDBOX", rows: [], total: 0 });
    }
    return json({
      plane: "SANDBOX",
      rows: [
        {
          our_reference: REFERENCE,
          status: "PAID",
          settled_amount_lyd: "25.0000",
          held_amount_lyd: null,
        },
      ],
      total: 1,
    });
  }
  return json({ code: "NOT_FOUND" }, 404);
}

function healthOnlyHandler(service: string, isHealthy: () => boolean): (req: Request) => Response {
  return (req: Request) => {
    const url = new URL(req.url);
    if (url.pathname === "/health") {
      if (!isHealthy()) return json({ status: "down", service }, 503);
      return json({ status: "ok", service });
    }
    return json({ code: "NOT_FOUND" }, 404);
  };
}

function portalHandler(req: Request): Response {
  const url = new URL(req.url);
  if (url.pathname === "/health") {
    if (!state.fakeRailsHealthy) {
      return json({ status: "ok", service: "fake-rails-back", executionPlane: "SANDBOX", ready: false });
    }
    return json({ status: "ok", service: "fake-rails-back", executionPlane: "SANDBOX", ready: true });
  }
  return json({ code: "NOT_FOUND" }, 404);
}

beforeAll(() => {
  for (const key of ENTRY_KEYS) savedEnv[key] = process.env[key];
  adminStub = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: adminHandler });
  merchantStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: healthOnlyHandler("merchant-back", () => true),
  });
  checkoutStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: healthOnlyHandler("checkout-back", () => state.checkoutHealthy),
  });
  portalStub = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: portalHandler });
  process.env.UAT_ADMIN_API = `http://127.0.0.1:${adminStub.port}`;
  process.env.UAT_MERCHANT_API = `http://127.0.0.1:${merchantStub.port}`;
  process.env.UAT_CHECKOUT_API = `http://127.0.0.1:${checkoutStub.port}`;
  process.env.UAT_FAKE_RAILS_PORTAL_URL = `http://127.0.0.1:${portalStub.port}`;
  process.env.UAT_VERIFIER_PASSWORD = "stub-verifier-password";
});

afterAll(() => {
  adminStub.stop(true);
  merchantStub.stop(true);
  checkoutStub.stop(true);
  portalStub.stop(true);
  for (const key of ENTRY_KEYS) {
    if (savedEnv[key] === undefined) delete process.env[key];
    else process.env[key] = savedEnv[key];
  }
});

beforeEach(() => {
  resetState();
});

function ctx(): VerifierContext {
  return {
    clients: createReadOnlyClients({ readOnly: true }),
    lastPreparedLinkKey: null,
    now: new Date("2026-12-24T00:00:00.000Z"),
  };
}

describe("v3 Check Now verifiers — specs and pass/fail with case present/absent", () => {
  test("v3 verifier specs are part of the combined lookup without changing legacy ids", () => {
    expect(V3_VERIFIER_IDS.length).toBe(7);
    for (const id of V3_VERIFIER_IDS) {
      expect(ALL_VERIFIER_SPECS[id]?.checkId).toBe(id);
      expect(V3_VERIFIER_SPECS[id]?.expected.length).toBeGreaterThan(0);
    }
    // legacy registry stays at 40 (verified by l5-verifiers.test.ts)
  });

  test("v3-stack-health passes with all services present and fails when checkout or backup is absent", async () => {
    const ok = await runV3Verifier("v3-stack-health", {}, ctx());
    expect(ok.status).toBe("PASSED");
    expect(ok.expected[0]).toContain("Admin edge /health");

    state.checkoutHealthy = false;
    const missingCheckout = await runV3Verifier("v3-stack-health", {}, ctx());
    expect(missingCheckout.status).toBe("FAILED");
    expect(missingCheckout.observed.join(" ")).toContain("Checkout edge /health: HTTP 503");
    resetState();

    state.backupHealthy = false;
    const missingBackup = await runV3Verifier("v3-stack-health", {}, ctx());
    expect(missingBackup.status).toBe("FAILED");

    resetState();
    state.fakeRailsHealthy = false;
    const badFakeRails = await runV3Verifier("v3-stack-health", {}, ctx());
    expect(badFakeRails.status).toBe("FAILED");
  });

  test("v3-admin-session passes with an authenticated principal and fails when the session endpoint is absent", async () => {
    const ok = await runV3Verifier("v3-admin-session", {}, ctx());
    expect(ok.status).toBe("PASSED");
    expect(ok.observed.join(" ")).toContain("principal.role=OPERATOR");

    state.authMeWorks = false;
    const bad = await runV3Verifier("v3-admin-session", {}, ctx());
    expect(bad.status).toBe("FAILED");
  });

  test("v3-sandbox-demo-workspace passes when seeded and fails after the workspace is empty", async () => {
    const ok = await runV3Verifier("v3-sandbox-demo-workspace", {}, ctx());
    expect(ok.status).toBe("PASSED");
    expect(ok.observed.join(" ")).toContain("links=3");
    expect(ok.observed.join(" ")).toContain("verified merchant");
    expect(ok.observed.join(" ")).toContain(LAB_MERCHANT_ID);

    state.demoSeeded = false;
    const bad = await runV3Verifier("v3-sandbox-demo-workspace", {}, ctx());
    expect(bad.status).toBe("FAILED");
    expect(bad.observed.join(" ")).toContain("links=0");
  });

  test("v3-sandbox-demo-workspace auto-resolves dev-merchant's Sandbox merchant and accepts optional merchantId without Data Lab", async () => {
    state.demoSeeded = false;
    state.devSandboxSeeded = true;
    const dev = await runV3Verifier("v3-sandbox-demo-workspace", {}, ctx());
    expect(dev.status).toBe("PASSED");
    expect(dev.observed.join(" ")).toContain(DEV_MERCHANT_ID);
    expect(dev.observed.join(" ")).toContain("Sandbox Merchant dddddddd");
    expect(dev.observed.join(" ")).toContain("dev-merchant Sandbox merchant");
    expect(dev.evidence.some((row) => row.label === "Verified Sandbox merchant" && row.summary.includes(DEV_MERCHANT_ID))).toBe(true);

    const explicit = await runV3Verifier("v3-sandbox-demo-workspace", { merchantId: DEV_MERCHANT_ID }, ctx());
    expect(explicit.status).toBe("PASSED");
    expect(explicit.observed.join(" ")).toContain("requested merchantId");

    const explicitEmpty = await runV3Verifier("v3-sandbox-demo-workspace", { merchantId: LAB_MERCHANT_ID }, ctx());
    expect(explicitEmpty.status).toBe("FAILED");
    expect(explicitEmpty.observed.join(" ")).toContain(LAB_MERCHANT_ID);

    state.demoSeeded = true;
    state.devSandboxSeeded = false;
    const lab = await runV3Verifier("v3-sandbox-demo-workspace", {}, ctx());
    expect(lab.status).toBe("PASSED");
    expect(lab.observed.join(" ")).toContain(LAB_MERCHANT_ID);
  });

  test("v3-dev-merchant-scope reports unscoped vs scoped practice merchant honestly", async () => {
    const ok = await runV3Verifier("v3-dev-merchant-scope", {}, ctx());
    expect(ok.status).toBe("PASSED");
    expect(ok.observed.join(" ")).toContain("appScopeIds=[]");
    expect(ok.observed.join(" ")).toContain("DEV_MERCHANT_UNSCOPED is applied");

    state.devMerchantScoped = true;
    const scoped = await runV3Verifier("v3-dev-merchant-scope", {}, ctx());
    expect(scoped.status).toBe("FAILED");
    expect(scoped.observed.join(" ")).toContain("APP_SCOPE_VIOLATION");
    expect(scoped.observed.join(" ")).toContain("scoped=true");
    resetState();

    state.devUserPresent = false;
    const missing = await runV3Verifier("v3-dev-merchant-scope", {}, ctx());
    expect(missing.status).toBe("FAILED");
    expect(missing.observed.join(" ")).toContain("not found");
  });

  test("v3-payment-settled-balanced and v3-four-way-match pass with the settled payment and fail when absent or mismatched", async () => {
    const settled = await runV3Verifier("v3-payment-settled-balanced", { reference: REFERENCE }, ctx());
    expect(settled.status).toBe("PASSED");
    expect(settled.observed.join(" ")).toContain("journal balanced=true totalDebit=25.3000");

    const fourWay = await runV3Verifier("v3-four-way-match", { reference: REFERENCE }, ctx());
    expect(fourWay.status).toBe("PASSED");
    expect(fourWay.observed.join(" ")).toContain("attemptGroup.successCount=1");
    expect(fourWay.observed.join(" ")).toContain("link attempt rows=1 total=1 oneAttempt=true");

    state.paymentPresent = false;
    const absent = await runV3Verifier("v3-payment-settled-balanced", { reference: REFERENCE }, ctx());
    expect(absent.status).toBe("FAILED");
    expect(absent.observed.join(" ")).toContain("Sandbox attempt rows for reference=0");

    resetState();
    state.paymentBadJournal = true;
    const mismatch = await runV3Verifier("v3-four-way-match", { reference: REFERENCE }, ctx());
    expect(mismatch.status).toBe("FAILED");
    expect(mismatch.observed.join(" ")).toContain("fiveLinesMatched=false");

    const missingParam = await runV3Verifier("v3-payment-settled-balanced", {}, ctx());
    expect(missingParam.status).toBe("FAILED");
    expect(missingParam.reason).toContain("Missing required parameter: reference");
  });

  test("v3-admin-dashboard passes with Live KPIs and zero drift, and fails when the invariant drifts", async () => {
    const ok = await runV3Verifier("v3-admin-dashboard", {}, ctx());
    expect(ok.status).toBe("PASSED");
    expect(ok.observed.join(" ")).toContain("ledger invariant ok=true drift=0.0000");

    state.invariantOk = false;
    const drift = await runV3Verifier("v3-admin-dashboard", {}, ctx());
    expect(drift.status).toBe("FAILED");
    expect(drift.observed.join(" ")).toContain("drift=1.0000");

    resetState();
    state.dashboardOk = false;
    const noStats = await runV3Verifier("v3-admin-dashboard", {}, ctx());
    expect(noStats.status).toBe("FAILED");
  });
});
