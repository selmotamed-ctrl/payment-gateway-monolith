import { afterAll, beforeAll, beforeEach, describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createUatServer, type UatServerInstance } from "../server/index.ts";
import {
  assertNoSecretsInText,
  identityEmail,
  identityEntry,
  readSecret,
} from "../server/credentials.ts";
import {
  createReadOnlyClients,
  ProductClient,
} from "../server/product-client.ts";
import {
  CANONICAL_CASE_ID,
  CANONICAL_CASE_MERCHANT_ID,
  CANONICAL_CASE_MERCHANT_NAME,
  CANONICAL_CASE_REF,
  OPERATOR_AUTHORITIES,
} from "../server/datalab/preflight.ts";
import { getLastPreparedLinkKey, runAction } from "../server/datalab/actions.ts";

type StubPlane = "admin" | "merchant" | "checkout";

const EMAILS = {
  verifier: "uat.verifier@pg.dev",
  datalab: "uat.datalab@pg.dev",
  operator: "uat.operator@pg.dev",
  caseBOwner: "uat.caseb.owner@uat.local",
} as const;

const TEST_SECRETS = {
  UAT_VERIFIER_PASSWORD: "test-verifier-password-91",
  UAT_DATA_LAB_PASSWORD: "test-datalab-password-92",
  UAT_OPERATOR_PASSWORD: "test-operator-password-93",
  UAT_CASE_B_OWNER_PASSWORD: "test-caseb-owner-password-94",
} as const;

const EMAIL_PASSWORD_KEY: Record<string, keyof typeof TEST_SECRETS> = {
  [EMAILS.verifier]: "UAT_VERIFIER_PASSWORD",
  [EMAILS.datalab]: "UAT_DATA_LAB_PASSWORD",
  [EMAILS.operator]: "UAT_OPERATOR_PASSWORD",
  [EMAILS.caseBOwner]: "UAT_CASE_B_OWNER_PASSWORD",
};

const LAB_MERCHANT_ID = "0192f6a0-1111-7111-8111-111111111111";

interface StubConfig {
  adminLoginFailEmails: Set<string>;
  merchantLoginFailEmails: Set<string>;
  mfaEmails: Set<string>;
  overviewPlane: string;
  fakeRailsOk: boolean;
  fakeRailsMessage: string | null;
  scenariosMode: "timeout" | "healthy";
  scenariosStatus: number;
  scenariosErrorCode: string;
  edfaliScenarioPresent: boolean;
  scenarioOverride: Record<string, unknown> | null;
  resetStatus: number;
  resetErrorCode: string;
  resetCounts: { attempts: number; applications: number; links: number; disputes: number };
  seedStatus: number;
  seedErrorCode: string;
  seedLinkKey: string | null;
  seedCounter: number;
  presetStatus: number;
  payStatus: number;
  payBodyOverride: Record<string, unknown> | null;
  cases: Array<Record<string, unknown>>;
  amlSearchMode: "filter" | "empty" | "passthrough";
  amlStatus: number;
  amlErrorCode: string;
  detailSubjectReference: string | null;
  operatorRole: string;
  operatorAuthorities: string[];
  operatorMeStatus: number;
  operatorMeCode: string;
  merchantPaymentsStatus: number;
  merchantPaymentsCode: string;
  merchantPaymentsMerchantId: string;
  merchantPaymentsEmpty: boolean;
}

interface RecordedRequest {
  plane: StubPlane;
  method: string;
  path: string;
  search: string;
  body: unknown;
  tokenChannel: string | null;
  tokenEmail: string | null;
}

interface StubState {
  config: StubConfig;
  requests: RecordedRequest[];
  tokens: Map<string, { channel: "admin" | "merchant"; email: string }>;
}

function canonicalCase(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    id: CANONICAL_CASE_ID,
    caseRef: CANONICAL_CASE_REF,
    confidential: true,
    status: "IN_REVIEW",
    severity: "HIGH",
    subjectType: "PAYMENT_ATTEMPT",
    subjectId: "10be6c18-d37b-747e-8889-0000000137a4",
    subjectReference: "PA-MXVMDH1X-9D1A69552A",
    merchantName: CANONICAL_CASE_MERCHANT_NAME,
    triggerReason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1",
    reviewerNotes: "private reviewer note DO-NOT-LEAK",
    amount: "19530.0000",
    evidence: [{ narrative: "confidential evidence narrative" }],
    ...overrides,
  };
}

function freshConfig(): StubConfig {
  return {
    adminLoginFailEmails: new Set(),
    merchantLoginFailEmails: new Set(),
    mfaEmails: new Set(),
    overviewPlane: "SANDBOX",
    fakeRailsOk: true,
    fakeRailsMessage: null,
    scenariosMode: "timeout",
    scenariosStatus: 200,
    scenariosErrorCode: "SERVER_ERROR",
    edfaliScenarioPresent: true,
    scenarioOverride: null,
    resetStatus: 200,
    resetErrorCode: "NOT_FOUND",
    resetCounts: { attempts: 1, applications: 1, links: 3, disputes: 0 },
    seedStatus: 201,
    seedErrorCode: "SERVER_ERROR",
    seedLinkKey: null,
    seedCounter: 0,
    presetStatus: 200,
    payStatus: 200,
    payBodyOverride: null,
    cases: [canonicalCase()],
    amlSearchMode: "filter",
    amlStatus: 200,
    amlErrorCode: "SERVER_ERROR",
    detailSubjectReference: null,
    operatorRole: "OPERATOR",
    operatorAuthorities: [...OPERATOR_AUTHORITIES],
    operatorMeStatus: 200,
    operatorMeCode: "SERVER_ERROR",
    merchantPaymentsStatus: 200,
    merchantPaymentsCode: "SERVER_ERROR",
    merchantPaymentsMerchantId: CANONICAL_CASE_MERCHANT_ID,
    merchantPaymentsEmpty: false,
  };
}

const stubState: StubState = {
  config: freshConfig(),
  requests: [],
  tokens: new Map(),
};

function scenarioFor(mode: "timeout" | "healthy"): Record<string, unknown> {
  if (mode === "healthy") {
    return {
      railCode: "edfali",
      gatewayCode: "edfali",
      enabled: true,
      overallFailureChancePercent: 0,
      phaseBreakdown: {
        initiateFailWeight: 0,
        submitFailWeight: 40,
        verifyFailWeight: 0,
        webhookFailWeight: 0,
        refundFailWeight: 0,
      },
      failureModeWeights: { TIMEOUT_HANG_ABOVE_STEP_TTL: 14 },
      latencyMs: { min: 20, max: 120 },
    };
  }
  return {
    railCode: "edfali",
    gatewayCode: "edfali",
    enabled: true,
    overallFailureChancePercent: 100,
    phaseBreakdown: {
      initiateFailWeight: 0,
      submitFailWeight: 100,
      verifyFailWeight: 0,
      webhookFailWeight: 0,
      refundFailWeight: 0,
    },
    failureModeWeights: { TIMEOUT_HANG_ABOVE_STEP_TTL: 100 },
    latencyMs: { min: 20, max: 120 },
  };
}

function respondJson(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8" },
  });
}

function apiError(status: number, code: string, message = "stub error"): Response {
  return respondJson(status, { error: { code, message } });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requireChannel(
  tokenInfo: { channel: "admin" | "merchant"; email: string } | undefined,
  channel: "admin" | "merchant",
): Response | null {
  if (!tokenInfo || tokenInfo.channel !== channel) {
    return apiError(401, "AUTH_INVALID", "invalid or missing channel token");
  }
  return null;
}

async function handleStub(plane: StubPlane, req: Request): Promise<Response> {
  const url = new URL(req.url);
  if (req.method === "GET" && url.pathname === "/") {
    return new Response("<!doctype html><html><body>portal</body></html>", {
      status: 200,
      headers: { "content-type": "text/html; charset=utf-8" },
    });
  }
  let body: unknown = null;
  if (req.method !== "GET" && req.method !== "HEAD") {
    const text = await req.text();
    if (text.trim().length > 0) {
      try {
        body = JSON.parse(text);
      } catch {
        body = text;
      }
    }
  }
  const authHeader = req.headers.get("authorization") ?? "";
  const token = authHeader.startsWith("Bearer ") ? authHeader.slice("Bearer ".length) : null;
  const tokenInfo = token ? stubState.tokens.get(token) : undefined;
  stubState.requests.push({
    plane,
    method: req.method,
    path: url.pathname,
    search: url.search,
    body,
    tokenChannel: tokenInfo?.channel ?? null,
    tokenEmail: tokenInfo?.email ?? null,
  });
  const config = stubState.config;

  if (plane === "admin" && req.method === "POST" && url.pathname === "/api/v1/admin/auth/login") {
    const identifier = isRecord(body) && typeof body.identifier === "string" ? body.identifier : "";
    const password = isRecord(body) && typeof body.password === "string" ? body.password : "";
    const key = EMAIL_PASSWORD_KEY[identifier];
    const valid =
      key !== undefined &&
      (key === "UAT_CASE_B_OWNER_PASSWORD"
        ? false
        : EMAILS.verifier === identifier ||
          EMAILS.datalab === identifier ||
          EMAILS.operator === identifier) &&
      password === TEST_SECRETS[key];
    if (!valid || config.adminLoginFailEmails.has(identifier)) {
      return apiError(401, "AUTH_INVALID", "invalid credentials");
    }
    if (config.mfaEmails.has(identifier)) {
      return respondJson(200, {
        mfaRequired: true,
        challengeId: "challenge-1",
        deliveryChannels: ["EMAIL"],
        destinationMasked: { email: "***" },
      });
    }
    const newToken = `tok_admin_${identifier}`;
    stubState.tokens.set(newToken, { channel: "admin", email: identifier });
    return respondJson(200, {
      token: newToken,
      expiresInSeconds: 3600,
      userInfo: { email: identifier },
    });
  }

  if (
    plane === "merchant" &&
    req.method === "POST" &&
    url.pathname === "/api/v1/merchant/auth/login"
  ) {
    const identifier = isRecord(body) && typeof body.identifier === "string" ? body.identifier : "";
    const password = isRecord(body) && typeof body.password === "string" ? body.password : "";
    const valid =
      identifier === EMAILS.caseBOwner &&
      password === TEST_SECRETS.UAT_CASE_B_OWNER_PASSWORD;
    if (!valid || config.merchantLoginFailEmails.has(identifier)) {
      return apiError(401, "AUTH_INVALID", "invalid credentials");
    }
    if (config.mfaEmails.has(identifier)) {
      return respondJson(200, {
        mfaRequired: true,
        challengeId: "challenge-merchant-1",
        deliveryChannels: ["EMAIL"],
        destinationMasked: { email: "***" },
      });
    }
    const newToken = `tok_merchant_${identifier}`;
    stubState.tokens.set(newToken, { channel: "merchant", email: identifier });
    return respondJson(200, {
      token: newToken,
      expiresInSeconds: 3600,
      userInfo: { email: identifier },
    });
  }

  if (plane === "checkout") {
    const payMatch = /^\/api\/v1\/pay\/([^/]+)$/.exec(url.pathname);
    if (req.method === "GET" && payMatch) {
      if (config.payStatus !== 200) {
        return apiError(config.payStatus, "PAY_STUB_ERROR", "pay summary failure");
      }
      const linkKey = decodeURIComponent(payMatch[1] ?? "");
      return respondJson(
        200,
        config.payBodyOverride ?? {
          supportConfig: {},
          env: "SANDBOX",
          executionPlane: "SANDBOX",
          testMode: true,
          linkKey,
          amount: "125.0000",
          currency: "LYD",
          status: "PENDING",
          visibleRails: [{ code: "edfali", name: "Edfali" }],
        },
      );
    }
    return apiError(404, "NOT_FOUND", "no checkout stub route");
  }

  if (plane === "merchant") {
    if (!url.pathname.startsWith("/api/v1/merchant/")) {
      return apiError(404, "NOT_FOUND", "no merchant stub route");
    }
    const authError = requireChannel(tokenInfo, "merchant");
    if (authError) return authError;
    if (req.method === "GET" && url.pathname === "/api/v1/merchant/payments") {
      if (config.merchantPaymentsStatus === 404) {
        return apiError(404, config.merchantPaymentsCode, "account missing");
      }
      if (config.merchantPaymentsStatus !== 200) {
        return apiError(config.merchantPaymentsStatus, config.merchantPaymentsCode, "payments failure");
      }
      const payments = config.merchantPaymentsEmpty
        ? []
        : [{ merchantId: config.merchantPaymentsMerchantId, reference: "PA-STUB" }];
      return respondJson(200, { payments, total: payments.length, page: 1, pageSize: 1 });
    }
    return apiError(404, "NOT_FOUND", "no merchant stub route");
  }

  if (!url.pathname.startsWith("/api/v1/admin/")) {
    return apiError(404, "NOT_FOUND", "no admin stub route");
  }
  const adminAuthError = requireChannel(tokenInfo, "admin");
  if (adminAuthError) return adminAuthError;

  if (req.method === "GET" && url.pathname === "/api/v1/admin/auth/me") {
    const email = tokenInfo?.email ?? "";
    if (email === EMAILS.operator) {
      if (config.operatorMeStatus === 404) {
        return apiError(404, config.operatorMeCode, "account missing");
      }
      if (config.operatorMeStatus !== 200) {
        return apiError(config.operatorMeStatus, config.operatorMeCode, "auth/me failure");
      }
      return respondJson(200, {
        principal: {
          role: config.operatorRole,
          authorities: [...config.operatorAuthorities],
        },
      });
    }
    return respondJson(200, {
      principal: { role: "OPERATOR", authorities: [...OPERATOR_AUTHORITIES] },
    });
  }

  if (req.method === "GET" && url.pathname === "/api/v1/admin/sandbox/overview") {
    return respondJson(200, {
      plane: config.overviewPlane,
      fakeRails: config.fakeRailsOk
        ? { ok: true }
        : { ok: false, message: config.fakeRailsMessage },
      reference: { rails: 20, gateways: 20, routes: 20, ready: true },
    });
  }

  if (req.method === "GET" && url.pathname === "/api/v1/admin/sandbox/fake-rails/scenarios") {
    if (config.scenariosStatus !== 200) {
      return apiError(config.scenariosStatus, config.scenariosErrorCode, "scenarios failure");
    }
    if (config.scenarioOverride !== null) {
      return respondJson(200, { rails: [], scenarios: [config.scenarioOverride] });
    }
    const scenarios = config.edfaliScenarioPresent
      ? [scenarioFor(config.scenariosMode)]
      : [{ ...scenarioFor("healthy"), railCode: "sadad" }];
    return respondJson(200, { rails: [], scenarios });
  }

  if (req.method === "POST" && url.pathname === "/api/v1/admin/sandbox/reset") {
    if (config.resetStatus !== 200) {
      return apiError(config.resetStatus, config.resetErrorCode, "reset failure");
    }
    const merchantId = isRecord(body) && typeof body.merchantId === "string" ? body.merchantId : "";
    return respondJson(200, {
      ok: true,
      merchantId,
      attempts: config.resetCounts.attempts,
      applications: config.resetCounts.applications,
      links: config.resetCounts.links,
      disputes: config.resetCounts.disputes,
      storageObjectsPurged: 0,
      storageLocksReleased: 0,
      storageBlobsTrashed: 0,
      storageCleanupSkipped: false,
      fakeCustomerAccountsRemoved: 0,
      message: "Sandbox reset complete",
    });
  }

  const seedMatch = /^\/api\/v1\/admin\/sandbox\/merchants\/([^/]+)\/seed$/.exec(url.pathname);
  if (req.method === "POST" && seedMatch) {
    if (config.seedStatus !== 201) {
      return apiError(config.seedStatus, config.seedErrorCode, "seed failure");
    }
    config.seedCounter += 1;
    const linkKey =
      config.seedLinkKey ?? `sbx_TESTLINK${String(config.seedCounter).padStart(2, "0")}KEY`;
    return respondJson(201, {
      ok: true,
      walletId: "0192f6a0-1111-7111-8111-111111111112",
      applicationId: "0192f6a0-1111-7111-8111-111111111113",
      linkKey,
      linkKeys: [linkKey],
      checkoutUrl: `/pay/${linkKey}`,
      checkoutUrls: [`/pay/${linkKey}`],
      testToken: "pg_test_SECRET_TOKEN_12345",
      testTokenWarning: "This pg_test_ token is shown once",
    });
  }

  const presetMatch =
    /^\/api\/v1\/admin\/sandbox\/fake-rails\/scenarios\/preset\/([^/]+)\/([^/]+)$/.exec(
      url.pathname,
    );
  if (req.method === "POST" && presetMatch) {
    if (config.presetStatus !== 200) {
      return apiError(config.presetStatus, "PRESET_FAILED", "preset failure");
    }
    const preset = decodeURIComponent(presetMatch[2] ?? "");
    config.scenariosMode = preset === "healthy" ? "healthy" : "timeout";
    return respondJson(200, { scenario: scenarioFor(config.scenariosMode) });
  }

  const merchantOverviewMatch =
    /^\/api\/v1\/admin\/sandbox\/merchants\/([^/]+)\/overview$/.exec(url.pathname);
  if (req.method === "GET" && merchantOverviewMatch) {
    return respondJson(200, {
      merchantId: decodeURIComponent(merchantOverviewMatch[1] ?? ""),
      counts: {
        wallets: 1,
        applications: 1,
        links: 3,
        attempts: 0,
        cashouts: 0,
        disputes: 0,
      },
      syncAudits: [],
      wallets: [],
    });
  }

  if (req.method === "GET" && url.pathname === "/api/v1/admin/aml/cases") {
    if (config.amlStatus !== 200) {
      return apiError(config.amlStatus, config.amlErrorCode, "aml list failure");
    }
    const search = url.searchParams.get("search") ?? "";
    const page = Math.max(1, Number(url.searchParams.get("page") ?? "1") || 1);
    const pageSize = Math.max(1, Number(url.searchParams.get("pageSize") ?? "20") || 20);
    let rows = config.cases;
    if (search.length > 0 && config.amlSearchMode === "empty") {
      return respondJson(200, { cases: [], total: 0, page, pageSize });
    }
    if (search.length > 0 && config.amlSearchMode === "filter") {
      rows = rows.filter((row) => {
        const text = JSON.stringify(row);
        return text.includes(search);
      });
    }
    const start = (page - 1) * pageSize;
    return respondJson(200, {
      cases: rows.slice(start, start + pageSize),
      total: rows.length,
      page,
      pageSize,
    });
  }

  const detailMatch = /^\/api\/v1\/admin\/aml\/cases\/([^/]+)$/.exec(url.pathname);
  if (req.method === "GET" && detailMatch) {
    if (config.amlStatus !== 200) {
      return apiError(config.amlStatus, config.amlErrorCode, "aml detail failure");
    }
    const id = decodeURIComponent(detailMatch[1] ?? "");
    const row = config.cases.find((entry) => entry.id === id);
    if (!row) return apiError(404, "AML_CASE_NOT_FOUND", "case not found");
    return respondJson(200, {
      case: {
        ...row,
        ...(config.detailSubjectReference !== null
          ? { subjectReference: config.detailSubjectReference }
          : {}),
      },
    });
  }

  return apiError(404, "NOT_FOUND", "no admin stub route");
}

let adminStub: ReturnType<typeof Bun.serve>;
let merchantStub: ReturnType<typeof Bun.serve>;
let checkoutStub: ReturnType<typeof Bun.serve>;
let main: UatServerInstance;
let tempDir: string;
let dbPath: string;
const savedEnv = new Map<string, string | undefined>();

const MANAGED_ENV = [
  "CREDENTIALS_DIRECTORY",
  "UAT_ADMIN_API",
  "UAT_MERCHANT_API",
  "UAT_CHECKOUT_API",
  "UAT_PUBLIC_CHECKOUT_URL",
  "UAT_LAB_MERCHANT_ID",
  "UAT_ADMIN_PORTAL_URL",
  "UAT_MERCHANT_PORTAL_URL",
  "UAT_CHECKOUT_PORTAL_URL",
  "UAT_FAKE_RAILS_PORTAL_URL",
  "UAT_VERIFIER_EMAIL",
  "UAT_DATA_LAB_EMAIL",
  "UAT_OPERATOR_EMAIL",
  "UAT_CASE_B_OWNER_EMAIL",
  "UAT_VERIFIER_PASSWORD",
  "UAT_DATA_LAB_PASSWORD",
  "UAT_OPERATOR_PASSWORD",
  "UAT_CASE_B_OWNER_PASSWORD",
];

function setBaseEnv(): void {
  for (const key of MANAGED_ENV) saveEnv(key);
  delete process.env.CREDENTIALS_DIRECTORY;
  delete process.env.UAT_VERIFIER_EMAIL;
  delete process.env.UAT_DATA_LAB_EMAIL;
  delete process.env.UAT_OPERATOR_EMAIL;
  delete process.env.UAT_CASE_B_OWNER_EMAIL;
  process.env.UAT_VERIFIER_PASSWORD = TEST_SECRETS.UAT_VERIFIER_PASSWORD;
  process.env.UAT_DATA_LAB_PASSWORD = TEST_SECRETS.UAT_DATA_LAB_PASSWORD;
  process.env.UAT_OPERATOR_PASSWORD = TEST_SECRETS.UAT_OPERATOR_PASSWORD;
  process.env.UAT_CASE_B_OWNER_PASSWORD = TEST_SECRETS.UAT_CASE_B_OWNER_PASSWORD;
  process.env.UAT_PUBLIC_CHECKOUT_URL = "http://127.0.0.1:8083";
  process.env.UAT_LAB_MERCHANT_ID = LAB_MERCHANT_ID;
}

function saveEnv(key: string): void {
  if (!savedEnv.has(key)) savedEnv.set(key, process.env[key]);
}

function restoreBaseEnv(): void {
  delete process.env.CREDENTIALS_DIRECTORY;
  process.env.UAT_VERIFIER_PASSWORD = TEST_SECRETS.UAT_VERIFIER_PASSWORD;
  process.env.UAT_DATA_LAB_PASSWORD = TEST_SECRETS.UAT_DATA_LAB_PASSWORD;
  process.env.UAT_OPERATOR_PASSWORD = TEST_SECRETS.UAT_OPERATOR_PASSWORD;
  process.env.UAT_CASE_B_OWNER_PASSWORD = TEST_SECRETS.UAT_CASE_B_OWNER_PASSWORD;
  process.env.UAT_PUBLIC_CHECKOUT_URL = "http://127.0.0.1:8083";
  process.env.UAT_LAB_MERCHANT_ID = LAB_MERCHANT_ID;
  process.env.UAT_ADMIN_PORTAL_URL = adminStub.url.toString();
  process.env.UAT_MERCHANT_API = merchantStub.url.toString();
  process.env.UAT_ADMIN_API = adminStub.url.toString();
  process.env.UAT_CHECKOUT_API = checkoutStub.url.toString();
  delete process.env.UAT_VERIFIER_EMAIL;
  delete process.env.UAT_DATA_LAB_EMAIL;
  delete process.env.UAT_OPERATOR_EMAIL;
  delete process.env.UAT_CASE_B_OWNER_EMAIL;
}

beforeAll(() => {
  adminStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: (req) => handleStub("admin", req),
  });
  merchantStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: (req) => handleStub("merchant", req),
  });
  checkoutStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: (req) => handleStub("checkout", req),
  });
  setBaseEnv();
  process.env.UAT_ADMIN_API = adminStub.url.toString();
  process.env.UAT_MERCHANT_API = merchantStub.url.toString();
  process.env.UAT_CHECKOUT_API = checkoutStub.url.toString();
  process.env.UAT_ADMIN_PORTAL_URL = adminStub.url.toString();
  tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-l5-datalab-"));
  dbPath = path.join(tempDir, "uat-studio.sqlite");
  main = createUatServer({ port: 0, dbPath });
});

afterAll(() => {
  main.stop();
  adminStub.stop(true);
  merchantStub.stop(true);
  checkoutStub.stop(true);
  for (const [key, value] of savedEnv) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
  fs.rmSync(tempDir, { recursive: true, force: true });
});

beforeEach(() => {
  stubState.config = freshConfig();
  stubState.requests.length = 0;
  restoreBaseEnv();
});

interface UatSession {
  sid: string;
  csrf: string;
}

async function bootstrap(): Promise<UatSession> {
  const res = await fetch(`${main.url}/api/bootstrap`);
  expect(res.status).toBe(200);
  const cookie = res.headers.get("set-cookie") ?? "";
  const match = /uat_sid=([^;]+)/.exec(cookie);
  const body = (await res.json()) as Record<string, unknown>;
  return {
    sid: match?.[1] ?? "",
    csrf: typeof body.csrfToken === "string" ? body.csrfToken : "",
  };
}

async function apiCall(
  pathName: string,
  options: {
    method?: string;
    session?: UatSession;
    body?: unknown;
    rawBody?: string;
    csrf?: boolean;
    headers?: Record<string, string>;
  } = {},
): Promise<{ status: number; json: any; text: string }> {
  const method = options.method ?? "GET";
  const headers: Record<string, string> = { ...(options.headers ?? {}) };
  if (options.session) {
    headers.cookie = `uat_sid=${options.session.sid}`;
    if (method !== "GET" && method !== "HEAD" && options.csrf !== false) {
      headers["x-pg-uat-csrf"] = options.session.csrf;
    }
  }
  let body: string | undefined = options.rawBody;
  if (options.body !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(options.body);
  } else if (options.rawBody !== undefined) {
    headers["content-type"] = "application/json";
  }
  const res = await fetch(`${main.url}${pathName}`, { method, headers, body });
  const text = await res.text();
  let json: any = null;
  try {
    json = JSON.parse(text);
  } catch {
    json = null;
  }
  return { status: res.status, json, text };
}

function requestPaths(): string[] {
  return stubState.requests.map((entry) => `${entry.method} ${entry.plane} ${entry.path}${entry.search}`);
}

function actionLogRows(): Array<{
  action_id: string;
  ok: number;
  result: string;
  summary: string;
}> {
  const db = new Database(dbPath, { readonly: true });
  try {
    return db
      .query("SELECT action_id, ok, result, summary FROM uat_action_logs ORDER BY rowid ASC")
      .all() as Array<{ action_id: string; ok: number; result: string; summary: string }>;
  } finally {
    db.close();
  }
}

describe("Data Lab credentials and ProductClient", () => {
  test("readSecret lookup order, one trailing newline trim, fixed four identities", () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-cred-"));
    const savedDir = process.env.CREDENTIALS_DIRECTORY;
    const savedPassword = process.env.UAT_DATA_LAB_PASSWORD;
    try {
      fs.writeFileSync(path.join(dir, "UAT_DATA_LAB_PASSWORD"), "file-win-secret\n");
      process.env.CREDENTIALS_DIRECTORY = dir;
      process.env.UAT_DATA_LAB_PASSWORD = "env-secret";
      expect(readSecret("UAT_DATA_LAB_PASSWORD")).toBe("file-win-secret");

      delete process.env.CREDENTIALS_DIRECTORY;
      process.env.UAT_DATA_LAB_PASSWORD = "env-only-secret\n";
      expect(readSecret("UAT_DATA_LAB_PASSWORD")).toBe("env-only-secret");

      const envFile = path.join(dir, "env-file-secret.txt");
      fs.writeFileSync(envFile, "from-path-secret\r\n");
      process.env.UAT_DATA_LAB_PASSWORD = envFile;
      expect(readSecret("UAT_DATA_LAB_PASSWORD")).toBe("from-path-secret");

      process.env.UAT_DATA_LAB_PASSWORD = "";
      expect(readSecret("UAT_DATA_LAB_PASSWORD")).toBeNull();
      delete process.env.UAT_DATA_LAB_PASSWORD;
      expect(readSecret("UAT_DATA_LAB_PASSWORD")).toBeNull();
      expect(readSecret("NOT_A_VALID_key")).toBeNull();
    } finally {
      if (savedDir === undefined) delete process.env.CREDENTIALS_DIRECTORY;
      else process.env.CREDENTIALS_DIRECTORY = savedDir;
      if (savedPassword === undefined) delete process.env.UAT_DATA_LAB_PASSWORD;
      else process.env.UAT_DATA_LAB_PASSWORD = savedPassword;
      fs.rmSync(dir, { recursive: true, force: true });
    }

    expect(identityEmail("verifier")).toBe("uat.verifier@pg.dev");
    expect(identityEmail("datalab")).toBe("uat.datalab@pg.dev");
    expect(identityEmail("operator")).toBe("uat.operator@pg.dev");
    expect(identityEmail("caseBOwner")).toBe("uat.caseb.owner@uat.local");
    expect(identityEntry("verifier").passwordKey).toBe("UAT_VERIFIER_PASSWORD");
    expect(identityEntry("datalab").passwordKey).toBe("UAT_DATA_LAB_PASSWORD");
    expect(identityEntry("operator").passwordKey).toBe("UAT_OPERATOR_PASSWORD");
    expect(identityEntry("caseBOwner").passwordKey).toBe("UAT_CASE_B_OWNER_PASSWORD");
    expect(identityEntry("caseBOwner").credentialFile).toBe("uat_case_b_owner_password");
    expect(identityEntry("datalab").loginEdge).toBe("admin");
    expect(identityEntry("caseBOwner").loginEdge).toBe("merchant");

    expect(() => new ProductClient({ identity: "admin" as any })).toThrow();
    expect(() => new ProductClient({ identity: "merchant" as any })).toThrow();
    expect(() => new ProductClient({ identity: "unknown" as any })).toThrow();
    expect(() => createReadOnlyClients({ readOnly: false } as any)).toThrow();

    const safe = "Preparation complete. sbx_public_link_key is visible.";
    expect(() => assertNoSecretsInText(safe)).not.toThrow();
    expect(() => assertNoSecretsInText(`${safe} ${TEST_SECRETS.UAT_DATA_LAB_PASSWORD}`)).toThrow();
    expect(() => assertNoSecretsInText(`${safe} pg_test_SECRET_TOKEN_12345`)).toThrow();
    expect(() => assertNoSecretsInText(`${safe} testTokenWarning`)).toThrow();
  });

  test("createReadOnlyClients returns four read-only clients; writes reject before network", async () => {
    const clients = createReadOnlyClients({ readOnly: true });
    expect(clients.verifier.readOnly).toBe(true);
    expect(clients.datalab.readOnly).toBe(true);
    expect(clients.operator.readOnly).toBe(true);
    expect(clients.caseBOwner.readOnly).toBe(true);
    expect(clients.verifier.identity).toBe("verifier");
    expect(clients.datalab.identity).toBe("datalab");
    expect(clients.operator.identity).toBe("operator");
    expect(clients.caseBOwner.identity).toBe("caseBOwner");

    for (const client of [clients.verifier, clients.datalab, clients.operator, clients.caseBOwner]) {
      const adminWrite = await client.adminPost("/sandbox/reset", {});
      expect(adminWrite.ok).toBe(false);
      expect(adminWrite.status).toBe(0);
      expect(adminWrite.code).toBe("READ_ONLY_VIOLATION");
      const merchantWrite = await client.merchantPost("/payments", {});
      expect(merchantWrite.code).toBe("READ_ONLY_VIOLATION");
    }
    const explicitReadOnly = new ProductClient({ readOnly: true, identity: "datalab" });
    expect((await explicitReadOnly.adminPost("/sandbox/reset", {})).code).toBe(
      "READ_ONLY_VIOLATION",
    );
    expect(stubState.requests.length).toBe(0);

    const merchantEdge = await clients.caseBOwner.edgeGet(
      "admin",
      `/api/v1/admin/aml/cases/${CANONICAL_CASE_ID}`,
    );
    expect(merchantEdge.ok).toBe(false);
    expect(merchantEdge.status).toBe(401);
    expect(merchantEdge.code).toBe("AUTH_INVALID");
    expect(stubState.requests.some((entry) => entry.plane === "admin")).toBe(true);
    expect(stubState.requests.some((entry) => entry.plane === "merchant" && entry.path.includes("auth/login"))).toBe(true);

    const blockedOnMerchantEdge = await clients.caseBOwner.edgeGet(
      "merchant",
      `/api/v1/admin/aml/cases/${CANONICAL_CASE_ID}`,
    );
    expect(blockedOnMerchantEdge.ok).toBe(false);
    expect(blockedOnMerchantEdge.status).toBe(404);
    expect(blockedOnMerchantEdge.code).toBe("NOT_FOUND");

    const beforeTraversal = stubState.requests.length;
    for (const badPath of [
      `/api/v1/admin/../internal/x`,
      `/internal/admin/x`,
      `https://evil.example/api/v1/admin/x`,
      "/api/v1/admin/\u0000x",
    ]) {
      const result = await clients.verifier.edgeGet("admin", badPath);
      expect(result.ok).toBe(false);
      expect(result.status).toBe(0);
    }
    expect(stubState.requests.length).toBe(beforeTraversal);

    const blockedPublic = await clients.verifier.publicGet("https://evil.example/");
    expect(blockedPublic.ok).toBe(false);
    expect(blockedPublic.code).toBe("PUBLIC_URL_NOT_ALLOWED");
    const portal = await clients.verifier.publicGet(`${adminStub.url.toString()}/`);
    expect(portal.ok).toBe(true);
    expect(portal.status).toBe(200);
    expect(String(portal.body)).toContain("portal");
  });

  test("each fixed identity logs in only with its own email/password and edge", async () => {
    const clients = createReadOnlyClients({ readOnly: true });
    await clients.verifier.adminGet("/auth/me");
    await clients.datalab.adminGet("/auth/me");
    await clients.operator.operatorGet("/auth/me");
    await clients.caseBOwner.merchantGet("/payments?page=1&pageSize=1");

    const logins = stubState.requests.filter((entry) => entry.path.endsWith("/auth/login"));
    expect(logins.length).toBe(4);
    const expected: Array<[string, "admin" | "merchant", keyof typeof TEST_SECRETS, string]> = [
      [EMAILS.verifier, "admin", "UAT_VERIFIER_PASSWORD", "/api/v1/admin/auth/login"],
      [EMAILS.datalab, "admin", "UAT_DATA_LAB_PASSWORD", "/api/v1/admin/auth/login"],
      [EMAILS.operator, "admin", "UAT_OPERATOR_PASSWORD", "/api/v1/admin/auth/login"],
      [EMAILS.caseBOwner, "merchant", "UAT_CASE_B_OWNER_PASSWORD", "/api/v1/merchant/auth/login"],
    ];
    for (const [email, plane, key, loginPath] of expected) {
      const found = logins.find(
        (entry) =>
          entry.plane === plane &&
          entry.path === loginPath &&
          isRecord(entry.body) &&
          entry.body.identifier === email,
      );
      expect(found !== undefined).toBe(true);
      expect(isRecord(found?.body) && found.body.password === TEST_SECRETS[key]).toBe(true);
    }
    const merchantEndpoint = stubState.requests.find((entry) => entry.path === "/api/v1/merchant/payments");
    expect(merchantEndpoint?.plane).toBe("merchant");
    expect(merchantEndpoint?.tokenEmail).toBe(EMAILS.caseBOwner);
    const operatorEndpoint = stubState.requests.find(
      (entry) => entry.plane === "admin" && entry.path === "/api/v1/admin/auth/me" && entry.tokenEmail === EMAILS.operator,
    );
    expect(operatorEndpoint !== undefined).toBe(true);
    expect(operatorEndpoint?.tokenChannel).toBe("admin");
  });
});

describe("Data Lab actions list, preflight cache, validation", () => {
  test("GET actions lists exactly three authored actions; removed ids 404; validation and limits", async () => {
    const session = await bootstrap();
    const noSession = await apiCall("/api/datalab/actions");
    expect(noSession.status).toBe(401);
    expect(noSession.json.code).toBe("UAT_SESSION_REQUIRED");

    const list = await apiCall("/api/datalab/actions", { session });
    expect(list.status).toBe(200);
    const ids = list.json.actions.map((entry: any) => entry.id).sort();
    expect(ids).toEqual(["find-case-b", "prepare-case-a", "reset-case-a"]);
    const prepare = list.json.actions.find((entry: any) => entry.id === "prepare-case-a");
    expect(prepare.title).toBe("Prepare timeout-on-confirm Sandbox payment");
    expect(prepare.plane).toBe("Sandbox");
    expect(prepare.mutates).toBe(true);
    expect(prepare.risk).toBe("Moderate");
    expect(prepare.confirmPhrase).toBe("PREPARE CASE A");
    expect(prepare.replaces).toEqual(["Case A preparation A1, A2 and A3"]);
    const reset = list.json.actions.find((entry: any) => entry.id === "reset-case-a");
    expect(reset.confirmPhrase).toBe("RESET CASE A");
    const findB = list.json.actions.find((entry: any) => entry.id === "find-case-b");
    expect(findB.confirmPhrase).toBeNull();
    expect(findB.mutates).toBe(false);
    expect(findB.plane).toBe("Live (read-only)");

    const oldAction = await apiCall(
      "/api/datalab/actions/prepare-databases/run",
      { method: "POST", session, body: { confirmPhrase: "PREPARE CASE A" } },
    );
    expect(oldAction.status).toBe(404);
    expect(oldAction.json.code).toBe("ACTION_NOT_FOUND");

    const noCsrf = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session,
      csrf: false,
      body: {},
    });
    expect(noCsrf.status).toBe(403);
    expect(noCsrf.json.code).toBe("UAT_CSRF_INVALID");

    const unknownPreflightKey = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session,
      body: { unexpected: true },
    });
    expect(unknownPreflightKey.status).toBe(400);
    expect(unknownPreflightKey.json.code).toBe("INVALID_REQUEST");

    const unknownRunKey = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: "PREPARE CASE A", extra: 1 },
    });
    expect(unknownRunKey.status).toBe(400);
    expect(unknownRunKey.json.code).toBe("INVALID_REQUEST");

    const badPhraseType = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: 7 },
    });
    expect(badPhraseType.status).toBe(400);
    expect(badPhraseType.json.code).toBe("INVALID_REQUEST");

    const oversizedPreflight = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session,
      rawBody: JSON.stringify({ pad: "x".repeat(1100) }),
    });
    expect(oversizedPreflight.status).toBe(413);

    const logs = await apiCall("/api/datalab/logs?limit=1000", { session });
    expect(logs.status).toBe(200);
    expect(Array.isArray(logs.json.logs)).toBe(true);
    expect(logs.json.logs.length).toBeLessThanOrEqual(100);
  });

  test("preflight failures: missing credential never touches network; per-session cache; confirmations", async () => {
    const savedDataLab = process.env.UAT_DATA_LAB_PASSWORD;
    const sessionA = await bootstrap();
    try {
      delete process.env.UAT_DATA_LAB_PASSWORD;
      delete process.env.CREDENTIALS_DIRECTORY;
      stubState.requests.length = 0;
      const pf = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
        method: "POST",
        session: sessionA,
        body: {},
      });
      expect(pf.status).toBe(200);
      expect(pf.json.ok).toBe(false);
      const checks = pf.json.checks as any[];
      expect(checks.map((entry) => entry.code)).toEqual([
        "CREDENTIALS_PRESENT",
        "ADMIN_LOGIN",
        "SANDBOX_PLANE",
        "FAKE_RAILS_REACHABLE",
        "API_CONTRACT",
      ]);
      expect(checks[0]).toEqual({
        code: "CREDENTIALS_PRESENT",
        label: "Data Lab service credential is present on this server",
        ok: false,
        detail:
          "Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.",
      });
      expect(checks.every((entry) => entry.ok === false)).toBe(true);
      expect(stubState.requests.length).toBe(0);
      expect(pf.text.includes(TEST_SECRETS.UAT_DATA_LAB_PASSWORD)).toBe(false);
      expect(() => assertNoSecretsInText(pf.text.replace("UAT_DATA_LAB_PASSWORD", "KEY"))).not.toThrow();

      const runAfterFail = await apiCall("/api/datalab/actions/prepare-case-a/run", {
        method: "POST",
        session: sessionA,
        body: { confirmPhrase: "PREPARE CASE A" },
      });
      expect(runAfterFail.status).toBe(409);
      expect(runAfterFail.json.code).toBe("PREFLIGHT_FAILED");
      expect(stubState.requests.length).toBe(0);
    } finally {
      if (savedDataLab === undefined) delete process.env.UAT_DATA_LAB_PASSWORD;
      else process.env.UAT_DATA_LAB_PASSWORD = savedDataLab;
    }

    const sessionB = await bootstrap();
    const sessionC = await bootstrap();
    const noPreflight = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session: sessionB,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(noPreflight.status).toBe(400);
    expect(noPreflight.json.code).toBe("PREFLIGHT_REQUIRED");

    stubState.requests.length = 0;
    const pass = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: sessionB,
      body: {},
    });
    expect(pass.status).toBe(200);
    expect(pass.json.ok).toBe(true);
    expect(pass.json.checks.length).toBe(5);
    expect(pass.json.checks.every((entry: any) => entry.ok === true)).toBe(true);

    const otherSession = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session: sessionC,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(otherSession.status).toBe(400);
    expect(otherSession.json.code).toBe("PREFLIGHT_REQUIRED");

    for (const phrase of [undefined, "prepare case a", " PREPARE CASE A", "PREPARE CASE A "]) {
      const attempt = await apiCall("/api/datalab/actions/prepare-case-a/run", {
        method: "POST",
        session: sessionB,
        body: phrase === undefined ? {} : { confirmPhrase: phrase },
      });
      expect(attempt.status).toBe(400);
      expect(attempt.json.code).toBe("CONFIRMATION_REQUIRED");
      expect(attempt.json.message).toBe("Type the exact confirmation phrase.");
    }
    expect(stubState.requests.some((entry) => entry.path.endsWith("/sandbox/reset"))).toBe(false);

    const findSession = await bootstrap();
    const savedVerifier = process.env.UAT_VERIFIER_PASSWORD;
    const savedOwner = process.env.UAT_CASE_B_OWNER_PASSWORD;
    try {
      delete process.env.UAT_VERIFIER_PASSWORD;
      delete process.env.UAT_CASE_B_OWNER_PASSWORD;
      const findPre = await apiCall("/api/datalab/actions/find-case-b/preflight", {
        method: "POST",
        session: findSession,
        body: {},
      });
      expect(findPre.status).toBe(200);
      expect(findPre.json.ok).toBe(false);
      const cred = (findPre.json.checks as any[]).find(
        (entry) => entry.code === "CREDENTIALS_PRESENT",
      );
      expect(cred.ok).toBe(false);
      expect(cred.label).toBe("Data Lab verifier credential is present on this server");
      expect(cred.detail).toBe(
        "Missing server credential: UAT_VERIFIER_PASSWORD (systemd LoadCredential uat_verifier_password). Ask the operator to redeploy the UAT service with the credential. Missing server credential: UAT_CASE_B_OWNER_PASSWORD (systemd LoadCredential uat_case_b_owner_password). Ask the operator to redeploy the UAT service with the credential.",
      );
    } finally {
      if (savedVerifier === undefined) delete process.env.UAT_VERIFIER_PASSWORD;
      else process.env.UAT_VERIFIER_PASSWORD = savedVerifier;
      if (savedOwner === undefined) delete process.env.UAT_CASE_B_OWNER_PASSWORD;
      else process.env.UAT_CASE_B_OWNER_PASSWORD = savedOwner;
    }
  });

  test("admin login, wrong plane, Fake Rails reachability and API contract failures", async () => {
    stubState.config.adminLoginFailEmails.add(EMAILS.datalab);
    const loginSession = await bootstrap();
    const adminPort = new URL(adminStub.url).host;
    const loginFail = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: loginSession,
      body: {},
    });
    expect(loginFail.status).toBe(200);
    expect(loginFail.json.ok).toBe(false);
    const loginCheck = (loginFail.json.checks as any[]).find((entry) => entry.code === "ADMIN_LOGIN");
    expect(loginCheck.ok).toBe(false);
    expect(loginCheck.detail).toBe(
      `Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on ${adminPort}.`,
    );
    expect(loginCheck.label).toBe("Data Lab admin session signs in at the Admin edge");
    const contractCheck = (loginFail.json.checks as any[]).find((entry) => entry.code === "API_CONTRACT");
    expect(contractCheck.detail).toBe(loginCheck.detail);
    const runFailed = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session: loginSession,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(runFailed.status).toBe(409);
    expect(runFailed.json.code).toBe("PREFLIGHT_FAILED");
    expect(stubState.requests.some((entry) => entry.path.endsWith("/sandbox/reset"))).toBe(false);

    stubState.config = freshConfig();
    stubState.config.overviewPlane = "LIVE";
    const planeSession = await bootstrap();
    const planeFail = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: planeSession,
      body: {},
    });
    expect(planeFail.json.ok).toBe(false);
    const planeCheck = (planeFail.json.checks as any[]).find((entry) => entry.code === "SANDBOX_PLANE");
    expect(planeCheck.ok).toBe(false);
    expect(planeCheck.detail).toBe(
      "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.",
    );

    stubState.config = freshConfig();
    stubState.config.fakeRailsOk = false;
    stubState.config.fakeRailsMessage = "core cannot reach emulator";
    const fakeSession = await bootstrap();
    const fakeFail = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: fakeSession,
      body: {},
    });
    expect(fakeFail.json.ok).toBe(false);
    const fakeCheck = (fakeFail.json.checks as any[]).find(
      (entry) => entry.code === "FAKE_RAILS_REACHABLE",
    );
    expect(fakeCheck.ok).toBe(false);
    expect(fakeCheck.detail).toBe(
      "The Sandbox overview reports fakeRails.ok=false: core cannot reach emulator. Check pg-fake-rails-back service.",
    );

    stubState.config.fakeRailsMessage = "";
    const blankReason = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: fakeSession,
      body: {},
    });
    expect(
      (blankReason.json.checks as any[]).find((entry) => entry.code === "FAKE_RAILS_REACHABLE").detail,
    ).toBe("The Sandbox overview reports fakeRails.ok=false: blocked. Check pg-fake-rails-back service.");

    stubState.config = freshConfig();
    stubState.config.edfaliScenarioPresent = false;
    const contractSession = await bootstrap();
    const contractFail = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: contractSession,
      body: {},
    });
    expect(contractFail.json.ok).toBe(false);
    expect(
      (contractFail.json.checks as any[]).find((entry) => entry.code === "API_CONTRACT").detail,
    ).toBe(
      "The Sandbox scenarios API check failed: scenarios[] has no railCode edfali. Check the Sandbox control endpoints and press Preflight again.",
    );

    stubState.config = freshConfig();
    stubState.config.scenariosStatus = 500;
    stubState.config.scenariosErrorCode = "SERVER_ERROR";
    const httpSession = await bootstrap();
    const httpFail = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session: httpSession,
      body: {},
    });
    expect(
      (httpFail.json.checks as any[]).find((entry) => entry.code === "API_CONTRACT").detail,
    ).toBe(
      "The Sandbox scenarios API check failed: HTTP 500 SERVER_ERROR. Check the Sandbox control endpoints and press Preflight again.",
    );
  });

  test("find-case-b preflight account/fixture failure details", async () => {
    const session = await bootstrap();
    const checkFor = async (): Promise<any> =>
      (
        await apiCall("/api/datalab/actions/find-case-b/preflight", {
          method: "POST",
          session,
          body: {},
        })
      ).json.checks;

    stubState.config.operatorRole = "COMPLIANCE";
    let checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "OPERATOR_ACCOUNT")).toMatchObject({
      ok: false,
      detail:
        "Check failed — uat.operator@pg.dev does not have the OPERATOR role and 8-key authority set. Ask the operator to run core-rs admin seed-uat.",
    });

    stubState.config = freshConfig();
    stubState.config.operatorAuthorities = [...OPERATOR_AUTHORITIES, "aml:read"];
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "OPERATOR_ACCOUNT").ok).toBe(false);

    stubState.config = freshConfig();
    stubState.config.operatorAuthorities = [...OPERATOR_AUTHORITIES.slice(0, 7)];
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "OPERATOR_ACCOUNT").ok).toBe(false);

    stubState.config = freshConfig();
    stubState.config.operatorAuthorities = ["*"];
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "OPERATOR_ACCOUNT").ok).toBe(false);

    stubState.config = freshConfig();
    stubState.config.merchantPaymentsMerchantId = "0192f6a0-2222-7222-8222-222222222222";
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "MERCHANT_ACCOUNT")).toMatchObject({
      ok: false,
      detail:
        "Check failed — uat.caseb.owner@uat.local is not bound to the canonical Case B merchant. Ask the operator to run core-rs admin seed-uat.",
    });

    stubState.config = freshConfig();
    stubState.config.merchantLoginFailEmails.add(EMAILS.caseBOwner);
    checks = await checkFor();
    const merchantHost = new URL(merchantStub.url).host;
    expect(checks.find((entry: any) => entry.code === "MERCHANT_ACCOUNT")).toMatchObject({
      ok: false,
      detail: `Merchant login failed for uat.caseb.owner@uat.local (HTTP 401 AUTH_INVALID). Check the credential value and that the Merchant edge is reachable on ${merchantHost}.`,
    });

    stubState.config = freshConfig();
    stubState.config.adminLoginFailEmails.add(EMAILS.verifier);
    checks = await checkFor();
    const adminHost = new URL(adminStub.url).host;
    expect(checks.find((entry: any) => entry.code === "AML_READ")).toMatchObject({
      ok: false,
      detail: `Admin login failed for uat.verifier@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on ${adminHost}.`,
    });

    stubState.config = freshConfig();
    stubState.config.cases = [canonicalCase({ id: "0192f6a0-9999-7999-8999-999999999999", caseRef: "AML-99999999" })];
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "AML_READ")).toMatchObject({
      ok: false,
      detail:
        "The seed has no confidential open case. Report this to the operator; Data Lab does not create one.",
    });

    stubState.config = freshConfig();
    stubState.config.operatorMeStatus = 404;
    stubState.config.operatorMeCode = "USER_NOT_FOUND";
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "OPERATOR_ACCOUNT")).toMatchObject({
      ok: false,
      detail:
        "Check failed — missing account: uat.operator@pg.dev. Ask the operator to run core-rs admin seed-uat.",
    });

    stubState.config = freshConfig();
    stubState.config.merchantPaymentsStatus = 404;
    stubState.config.merchantPaymentsCode = "USER_NOT_FOUND";
    checks = await checkFor();
    expect(checks.find((entry: any) => entry.code === "MERCHANT_ACCOUNT")).toMatchObject({
      ok: false,
      detail:
        "Check failed — missing account: uat.caseb.owner@uat.local. Ask the operator to run core-rs admin seed-uat.",
    });

    stubState.config = freshConfig();
    checks = await checkFor();
    expect(checks.map((entry: any) => entry.code)).toEqual([
      "CREDENTIALS_PRESENT",
      "AML_READ",
      "OPERATOR_ACCOUNT",
      "MERCHANT_ACCOUNT",
    ]);
    expect(checks.every((entry: any) => entry.ok === true)).toBe(true);
    expect(checks.map((entry: any) => entry.label)).toEqual([
      "Data Lab verifier credential is present on this server",
      "Verifier session can read the AML case queue",
      "uat.operator@pg.dev exists with role OPERATOR and no AML authority",
      "The owning merchant fixture account exists for the case's merchant",
    ]);
  });
});

describe("Data Lab prepare/reset/find execution", () => {
  test("prepare-case-a order, bodies, workspace counts, redaction and repeat link; reset clears state", async () => {
    const session = await bootstrap();
    const pf = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session,
      body: {},
    });
    expect(pf.status).toBe(200);
    expect(pf.json.ok).toBe(true);
    expect(stubState.requests.some((entry) => entry.path.endsWith("/sandbox/reset"))).toBe(false);

    stubState.requests.length = 0;
    const res = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(res.status).toBe(200);
    expect(res.json.ok).toBe(true);
    const result = res.json.result;
    expect(result.linkKey.startsWith("sbx_")).toBe(true);
    expect(result.checkoutUrl).toBe(`http://127.0.0.1:8083/pay/${result.linkKey}`);
    expect(result.amount).toBe("125.0000");
    expect(result.currency).toBe("LYD");
    expect(result.rail).toBe("edfali");
    expect(result.merchantId).toBe(LAB_MERCHANT_ID);
    expect(result.workspace).toEqual({ wallets: 1, applications: 1, links: 3, payments: 0 });
    expect(result.scenario).toEqual({
      preset: "timeout_on_confirm",
      overallFailureChancePercent: 100,
      submitFailWeight: 100,
      timeoutHangWeight: 100,
    });
    expect(result.ready).toBe(true);
    expect(result.verification.checkId).toBe("case-a-ready");
    expect(result.verification.status).toBe("PASSED");
    expect(result.verification.reason).toBeNull();
    expect(result.verification.fixHint).toBeNull();
    expect(result.verification.observed.length).toBeGreaterThan(0);
    expect(result.verification.expected.length).toBe(2);
    expect(result.verification.evidence.length).toBeGreaterThan(0);
    expect(res.json.verification).toEqual(result.verification);
    expect(res.json.didForYou).toEqual([
      "Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.",
      "Applied timeout_on_confirm to edfali on the Sandbox plane.",
      "Returned the link key and rail so the shared ready check can prove both facts.",
    ]);
    expect(res.json.error).toBeUndefined();
    expect(res.json.logId.length).toBeGreaterThan(0);
    expect(res.text.includes("testToken")).toBe(false);
    expect(res.text.includes("pg_test_SECRET_TOKEN_12345")).toBe(false);
    expect(res.text.includes(TEST_SECRETS.UAT_DATA_LAB_PASSWORD)).toBe(false);
    expect(() => assertNoSecretsInText(res.text)).not.toThrow();
    expect(getLastPreparedLinkKey(session.sid)).toBe(result.linkKey);

    const actionRequests = stubState.requests.filter((entry) => !entry.path.endsWith("/auth/login"));
    const firstOps = actionRequests.slice(0, 6).map((entry) => `${entry.method} ${entry.plane} ${entry.path}`);
    expect(firstOps).toEqual([
      "POST admin /api/v1/admin/sandbox/reset",
      `POST admin /api/v1/admin/sandbox/merchants/${LAB_MERCHANT_ID}/seed`,
      "POST admin /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm",
      `GET checkout /api/v1/pay/${result.linkKey}`,
      "GET admin /api/v1/admin/sandbox/fake-rails/scenarios",
      `GET admin /api/v1/admin/sandbox/merchants/${LAB_MERCHANT_ID}/overview`,
    ]);
    const resetReq = actionRequests[0];
    expect(resetReq.body).toEqual({
      merchantId: LAB_MERCHANT_ID,
      confirm: "RESET",
      checklist: [
        "MERCHANT_SCOPE_VERIFIED",
        "LIVE_ISOLATION_CONFIRMED",
        "RESET_IMPACT_ACKNOWLEDGED",
        "AUTHORITY_CONFIRMED",
      ],
    });
    expect(typeof (resetReq.body as any).confirm).toBe("string");
    expect(actionRequests[1].body).toEqual({});
    expect(actionRequests[2].body).toEqual({});
    expect(
      stubState.requests.some((entry) => JSON.stringify(entry.body ?? "").includes("PREPARE CASE A")),
    ).toBe(false);
    expect(
      stubState.requests.filter((entry) => entry.method !== "GET" && !entry.path.endsWith("/auth/login") && entry.path !== "/api/v1/admin/sandbox/reset" && !entry.path.includes("/seed") && !entry.path.includes("/preset/")).length,
    ).toBe(0);

    const dbRow = actionLogRows().filter((row) => row.action_id === "prepare-case-a").at(-1);
    expect(dbRow?.ok).toBe(1);
    expect(String(dbRow?.result).includes("sbx_")).toBe(true);
    expect(String(dbRow?.result).includes("testToken")).toBe(false);
    expect(String(dbRow?.result).includes("pg_test_")).toBe(false);
    expect(String(dbRow?.summary).includes("testToken")).toBe(false);
    expect(String(dbRow?.summary).includes("pg_test_SECRET_TOKEN_12345")).toBe(false);
    expect(dbRow?.summary).toBe(
      `prepared Sandbox link ${result.linkKey} for edfali timeout_on_confirm`,
    );
    expect(() => assertNoSecretsInText(`${dbRow?.result} ${dbRow?.summary}`)).not.toThrow();

    stubState.requests.length = 0;
    const repeat = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(repeat.status).toBe(200);
    expect(repeat.json.ok).toBe(true);
    expect(repeat.json.result.linkKey.startsWith("sbx_")).toBe(true);
    expect(repeat.json.result.linkKey).not.toBe(result.linkKey);
    expect(repeat.json.result.ready).toBe(true);
    expect(getLastPreparedLinkKey(session.sid)).toBe(repeat.json.result.linkKey);

    stubState.requests.length = 0;
    const pfReset = await apiCall("/api/datalab/actions/reset-case-a/preflight", {
      method: "POST",
      session,
      body: {},
    });
    expect(pfReset.status).toBe(200);
    expect(pfReset.json.ok).toBe(true);
    stubState.requests.length = 0;
    const missingPhrase = await apiCall("/api/datalab/actions/reset-case-a/run", {
      method: "POST",
      session,
      body: {},
    });
    expect(missingPhrase.status).toBe(400);
    expect(missingPhrase.json.code).toBe("CONFIRMATION_REQUIRED");
    const resetRes = await apiCall("/api/datalab/actions/reset-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: "RESET CASE A" },
    });
    expect(resetRes.status).toBe(200);
    expect(resetRes.json.ok).toBe(true);
    expect(resetRes.json.result.reset).toEqual({
      links: 3,
      applications: 1,
      attempts: 1,
      disputes: 0,
    });
    expect(resetRes.json.result.scenario).toEqual({
      preset: "healthy",
      overallFailureChancePercent: 0,
      submitFailWeight: 40,
      timeoutHangWeight: 14,
    });
    expect(resetRes.json.result.ready).toBe(true);
    expect(resetRes.json.result.verification.checkId).toBe("case-a-healthy-scenario");
    expect(resetRes.json.result.verification.status).toBe("PASSED");
    expect(resetRes.json.verification).toEqual(resetRes.json.result.verification);
    expect(resetRes.json.didForYou).toEqual([
      "Reset the fixed Sandbox lab merchant workspace.",
      "Restored Edfali to Healthy baseline on the Sandbox plane.",
    ]);
    expect(resetRes.text.includes("testToken")).toBe(false);
    expect(getLastPreparedLinkKey(session.sid)).toBeNull();
    expect(
      stubState.requests.some((entry) => entry.path.includes("/seed")),
    ).toBe(false);
    const resetActionRequests = stubState.requests.filter(
      (entry) => !entry.path.endsWith("/auth/login"),
    );
    const resetOps = resetActionRequests.map((entry) => `${entry.method} ${entry.path}`);
    expect(resetOps.slice(0, 3)).toEqual([
      "POST /api/v1/admin/sandbox/reset",
      "POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy",
      "GET /api/v1/admin/sandbox/fake-rails/scenarios",
    ]);
    expect(resetActionRequests[0].body).toEqual(resetReq.body);
    expect(resetActionRequests[1].body).toEqual({});
    const resetLog = actionLogRows().filter((row) => row.action_id === "reset-case-a").at(-1);
    expect(resetLog?.ok).toBe(1);
    expect(String(resetLog?.summary)).toBe(
      "reset Sandbox lab workspace and restored Edfali healthy baseline",
    );
  });

  test("upstream failures fail honestly: seed 500, reset 404, verification still present, logs only step/code/message", async () => {
    const session = await bootstrap();
    const pf = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session,
      body: {},
    });
    expect(pf.json.ok).toBe(true);

    stubState.config.seedStatus = 500;
    stubState.config.seedErrorCode = "SEED_BROKEN";
    const seedFail = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(seedFail.status).toBe(200);
    expect(seedFail.json.ok).toBe(false);
    expect(seedFail.json.result).toBeUndefined();
    expect(seedFail.json.didForYou).toEqual([]);
    expect(seedFail.json.error.step).toBe("seed");
    expect(seedFail.json.error.code).toBe("SEED_BROKEN");
    expect(seedFail.json.verification.checkId).toBe("case-a-ready");
    expect(seedFail.json.verification.status).toBe("FAILED");
    expect(seedFail.json.verification.observed.length).toBeGreaterThan(0);
    expect(seedFail.json.verification.evidence.length).toBeGreaterThan(0);
    const seedLog = actionLogRows().filter((row) => row.action_id === "prepare-case-a").at(-1);
    expect(seedLog?.ok).toBe(0);
    expect(Object.keys(JSON.parse(String(seedLog?.result))).sort()).toEqual([
      "code",
      "message",
      "step",
    ]);

    stubState.config = freshConfig();
    stubState.config.resetStatus = 404;
    stubState.config.resetErrorCode = "SANDBOX_MERCHANT_NOT_FOUND";
    stubState.requests.length = 0;
    const resetFail = await apiCall("/api/datalab/actions/prepare-case-a/run", {
      method: "POST",
      session,
      body: { confirmPhrase: "PREPARE CASE A" },
    });
    expect(resetFail.status).toBe(200);
    expect(resetFail.json.ok).toBe(false);
    expect(resetFail.json.error.step).toBe("reset");
    expect(resetFail.json.error.code).toBe("SANDBOX_MERCHANT_NOT_FOUND");
    expect(resetFail.json.verification.checkId).toBe("case-a-ready");
    expect(resetFail.json.verification.status).toBe("FAILED");
    expect(stubState.requests.some((entry) => entry.path.includes("/seed"))).toBe(false);

    stubState.config = freshConfig();
    const resetSession = await bootstrap();
    const resetPf = await apiCall("/api/datalab/actions/reset-case-a/preflight", {
      method: "POST",
      session: resetSession,
      body: {},
    });
    expect(resetPf.json.ok).toBe(true);
    stubState.config.resetStatus = 404;
    stubState.config.resetErrorCode = "SANDBOX_MERCHANT_NOT_FOUND";
    const resetActionFail = await apiCall("/api/datalab/actions/reset-case-a/run", {
      method: "POST",
      session: resetSession,
      body: { confirmPhrase: "RESET CASE A" },
    });
    expect(resetActionFail.status).toBe(200);
    expect(resetActionFail.json.ok).toBe(false);
    expect(resetActionFail.json.error.step).toBe("reset");
    expect(resetActionFail.json.error.code).toBe("SANDBOX_MERCHANT_NOT_FOUND");
    expect(resetActionFail.json.verification.checkId).toBe("case-a-healthy-scenario");
    expect(resetActionFail.json.verification.status).toBe("FAILED");
    expect(stubState.requests.some((entry) => entry.path.endsWith("/preset/edfali/healthy"))).toBe(false);

    stubState.config = freshConfig();
    const amlSession = await bootstrap();
    const findPf = await apiCall("/api/datalab/actions/find-case-b/preflight", {
      method: "POST",
      session: amlSession,
      body: {},
    });
    expect(findPf.json.ok).toBe(true);
    stubState.config.amlStatus = 500;
    stubState.config.amlErrorCode = "AML_BROKEN";
    const amlFail = await apiCall("/api/datalab/actions/find-case-b/run", {
      method: "POST",
      session: amlSession,
      body: {},
    });
    expect(amlFail.status).toBe(200);
    expect(amlFail.json.ok).toBe(false);
    expect(amlFail.json.error).toMatchObject({ step: "lookup", code: "AML_BROKEN" });
    expect(amlFail.json.verification.checkId).toBe("datalab-case-b-ready");
    expect(amlFail.json.verification.status).toBe("FAILED");
  });

  test("find-case-b returns only canonical non-confidential identifiers and works with pagination fallback", async () => {
    const session = await bootstrap();
    const pf = await apiCall("/api/datalab/actions/find-case-b/preflight", {
      method: "POST",
      session,
      body: {},
    });
    expect(pf.status).toBe(200);
    expect(pf.json.ok).toBe(true);
    stubState.requests.length = 0;

    const res = await apiCall("/api/datalab/actions/find-case-b/run", {
      method: "POST",
      session,
      body: {},
    });
    expect(res.status).toBe(200);
    expect(res.json.ok).toBe(true);
    const result = res.json.result;
    expect(Object.keys(result).sort()).toEqual(
      [
        "accounts",
        "allowedRole",
        "caseId",
        "caseRef",
        "confidential",
        "deniedRole",
        "merchantEmail",
        "subjectReference",
        "verification",
      ].sort(),
    );
    expect(result.caseId).toBe(CANONICAL_CASE_ID);
    expect(result.caseRef).toBe(CANONICAL_CASE_REF);
    expect(result.subjectReference).toBe("PA-MXVMDH1X-9D1A69552A");
    expect(result.merchantEmail).toBe("zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly");
    expect(result.confidential).toBe(true);
    expect(result.allowedRole).toEqual(["COMPLIANCE", "MLRO"]);
    expect(result.deniedRole).toBe("OPERATOR");
    expect(result.accounts).toEqual({
      operator: "uat.operator@pg.dev",
      merchantOwner: "uat.caseb.owner@uat.local",
    });
    expect(result.verification.checkId).toBe("datalab-case-b-ready");
    expect(result.verification.status).toBe("PASSED");
    expect(res.json.verification).toEqual(result.verification);
    expect(res.json.didForYou).toEqual([
      "Found one seeded confidential open AML case and returned only its non-confidential identifiers.",
      "Confirmed the owning merchant account and the non-AML OPERATOR account exist.",
      "Pre-filled the reviewer, operator and merchant comparisons for the shared ready check.",
    ]);
    for (const forbidden of [
      "triggerReason",
      "reviewerNotes",
      "trigger_reason",
      "reviewer_notes",
      "subjectName",
      "AML_RULE:",
      "DO-NOT-LEAK",
      "private reviewer note",
      "confidential evidence narrative",
      "19530.0000",
    ]) {
      expect(res.text.includes(forbidden)).toBe(false);
    }
    expect(() => assertNoSecretsInText(res.text)).not.toThrow();

    const runRequests = stubState.requests;
    expect(runRequests.some((entry) => entry.path.includes("/aml/cases") && entry.search.includes("search=AML-00021565"))).toBe(true);
    expect(runRequests.some((entry) => entry.path === "/api/v1/admin/aml/cases" && entry.search.includes("pageSize=200"))).toBe(false);
    expect(runRequests.some((entry) => entry.method === "POST" && !entry.path.endsWith("/auth/login"))).toBe(false);
    expect(runRequests.some((entry) => entry.path.endsWith("/sandbox/reset"))).toBe(false);
    expect(runRequests.some((entry) => entry.path.includes("/sandbox/merchants"))).toBe(false);
    const loginPaths = runRequests.filter((entry) => entry.path.endsWith("/auth/login"));
    expect(loginPaths.some((entry) => entry.path === "/api/v1/admin/auth/login" && isRecord(entry.body) && entry.body.identifier === EMAILS.verifier)).toBe(true);
    expect(loginPaths.some((entry) => entry.path === "/api/v1/admin/auth/login" && isRecord(entry.body) && entry.body.identifier === EMAILS.operator)).toBe(true);
    expect(loginPaths.some((entry) => entry.path === "/api/v1/merchant/auth/login" && isRecord(entry.body) && entry.body.identifier === EMAILS.caseBOwner)).toBe(true);

    // Full-pagination fallback: >50 decoy cases, search returns zero before WP-05, canonical on page 3.
    stubState.config = freshConfig();
    const decoys = Array.from({ length: 449 }, (_, index) =>
      canonicalCase({
        id: `0192f6a0-0000-7000-8000-${String(index + 1).padStart(12, "0")}`,
        caseRef: `AML-DECOY-${String(index + 1).padStart(5, "0")}`,
        triggerReason: "AML_RULE:DECOY",
        reviewerNotes: "decoy secret note",
      }),
    );
    stubState.config.cases = [...decoys, canonicalCase()];
    stubState.config.amlSearchMode = "empty";
    const pageSession = await bootstrap();
    const pagePf = await apiCall("/api/datalab/actions/find-case-b/preflight", {
      method: "POST",
      session: pageSession,
      body: {},
    });
    expect(pagePf.json.ok).toBe(true);
    stubState.requests.length = 0;
    const pageRun = await apiCall("/api/datalab/actions/find-case-b/run", {
      method: "POST",
      session: pageSession,
      body: {},
    });
    expect(pageRun.status).toBe(200);
    expect(pageRun.json.ok).toBe(true);
    expect(pageRun.json.result.caseId).toBe(CANONICAL_CASE_ID);
    expect(pageRun.json.result.caseRef).toBe(CANONICAL_CASE_REF);
    expect(pageRun.json.result.verification.status).toBe("PASSED");
    const pageCalls = stubState.requests
      .filter((entry) => entry.path === "/api/v1/admin/aml/cases")
      .map((entry) => entry.search);
    expect(pageCalls.some((search) => search.includes("page=1&pageSize=200"))).toBe(true);
    expect(pageCalls.some((search) => search.includes("page=3&pageSize=200"))).toBe(true);
    expect(pageRun.text.includes("decoy secret note")).toBe(false);

    // Detail fallback derives subjectReference when the list row omits it.
    stubState.config = freshConfig();
    stubState.config.cases = [canonicalCase({ subjectReference: "" })];
    stubState.config.detailSubjectReference = "PA-DETAILED-0001";
    const detailSession = await bootstrap();
    const detailPf = await apiCall("/api/datalab/actions/find-case-b/preflight", {
      method: "POST",
      session: detailSession,
      body: {},
    });
    expect(detailPf.json.ok).toBe(true);
    stubState.requests.length = 0;
    const detailRun = await apiCall("/api/datalab/actions/find-case-b/run", {
      method: "POST",
      session: detailSession,
      body: {},
    });
    expect(detailRun.status).toBe(200);
    expect(detailRun.json.ok).toBe(true);
    expect(detailRun.json.result.subjectReference).toBe("PA-DETAILED-0001");
    expect(
      stubState.requests.some((entry) => entry.path === `/api/v1/admin/aml/cases/${CANONICAL_CASE_ID}`),
    ).toBe(true);

    // No canonical case at run time: no arbitrary confidential row is returned.
    stubState.config = freshConfig();
    const liveSession = await bootstrap();
    const livePf = await apiCall("/api/datalab/actions/find-case-b/preflight", {
      method: "POST",
      session: liveSession,
      body: {},
    });
    expect(livePf.json.ok).toBe(true);
    stubState.config.cases = [canonicalCase({ id: "0192f6a0-9999-7999-8999-999999999999", caseRef: "AML-OTHER" })];
    const absentRun = await apiCall("/api/datalab/actions/find-case-b/run", {
      method: "POST",
      session: liveSession,
      body: {},
    });
    expect(absentRun.status).toBe(200);
    expect(absentRun.json.ok).toBe(false);
    expect(absentRun.json.result).toBeUndefined();
    expect(absentRun.json.error).toEqual({
      step: "lookup",
      code: "NO_CONFIDENTIAL_CASE",
      message: "The seed has no confidential open case AML-00021565 on this plane.",
    });
    expect(absentRun.json.didForYou).toEqual([]);
    expect(absentRun.json.verification.checkId).toBe("datalab-case-b-ready");
    expect(absentRun.json.verification.status).toBe("FAILED");
    expect(absentRun.text.includes("AML-OTHER")).toBe(false);
    expect(absentRun.text.includes("triggerReason")).toBe(false);
    expect(absentRun.text.includes("reviewerNotes")).toBe(false);

    const absentLog = actionLogRows().filter((row) => row.action_id === "find-case-b").at(-1);
    expect(absentLog?.ok).toBe(0);
    expect(Object.keys(JSON.parse(String(absentLog?.result))).sort()).toEqual([
      "code",
      "message",
      "step",
    ]);
  });

  test("direct runAction uses bound session store and honours preflight/session isolation", async () => {
    const session = await bootstrap();
    const pf = await apiCall("/api/datalab/actions/prepare-case-a/preflight", {
      method: "POST",
      session,
      body: {},
    });
    expect(pf.json.ok).toBe(true);
    const result = await runAction("prepare-case-a", "PREPARE CASE A", session.sid);
    expect(result.ok).toBe(true);
    expect(result.verification.status).toBe("PASSED");
    await expect(runAction("prepare-case-a", "PREPARE CASE A", "unknown-session")).rejects.toMatchObject({
      status: 400,
      code: "PREFLIGHT_REQUIRED",
    });
  });
});
