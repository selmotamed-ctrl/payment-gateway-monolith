import { EMULATED_PROVIDERS } from "../catalog/providers.ts";
import { afterAll, beforeAll, beforeEach, describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createUatServer, type UatServerInstance } from "../server/index.ts";
import {
  createReadOnlyClients,
  ProductClient,
} from "../server/product-client.ts";
import { VERIFIER_IDS } from "../server/verifiers/registry.ts";
import { runVerifier } from "../server/verifiers/registry.ts";
import type { VerifierContext } from "../server/verifiers/support.ts";
import { VERIFIER_SPECS } from "../catalog/l5/verifiers.ts";
import { OPERATOR_AUTHORITIES } from "../server/datalab/preflight.ts";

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

const AT_AWAIT = "11111111-1111-4111-8111-111111111111";
const AT_UNKNOWN = "22222222-2222-4222-8222-222222222222";
const AT_NOCHARGE = "33333333-3333-4333-8333-333333333333";
const AT_APPROVED = "44444444-4444-4444-8444-444444444444";
const AT_SUCCEEDED = "55555555-5555-4555-8555-555555555555";
const AT_VERIFYING = "66666666-6666-4666-8666-666666666666";
const LINK_ID = "77777777-7777-4777-8777-777777777777";
const JOURNAL_ENTRY_ID = "88888888-8888-4888-8888-888888888888";
const MAIN_JOURNAL_ENTRY_ID = "99999999-9999-4999-8999-999999999999";
const CANONICAL_CASE_ID = "10be6c18-d37b-747e-8889-000000021565";
const CANONICAL_CASE_REF = "AML-00021565";
const CANONICAL_MERCHANT_ID = "10be6c18-d37b-747e-8889-0000000000e2";
const CANONICAL_MERCHANT_NAME = "زينب الغرياني للمواد الغذائية - مصراتة";
const CANONICAL_SUBJECT_REF = "PA-MXVMDH1X-9D1A69552A";

interface StubConfig {
  duplicateProvider?: boolean;
  scenarioMode: "timeout" | "healthy";
  overviewPlane: string;
  amlSearchSupported: boolean;
  operatorAmlAllowed: boolean;
  merchantsBareSummary: boolean;
  merchantsMissingKyb: boolean;
  approvalsByDomainObject: boolean;
  backupsOmitWal: boolean;
  blankAttemptStatus: boolean;
  replaySuccessCountZero: boolean;
  unfilteredLinkList: boolean;
}

function freshConfig(): StubConfig {
  return {
    scenarioMode: "timeout",
    overviewPlane: "SANDBOX",
    amlSearchSupported: true,
    operatorAmlAllowed: false,
    merchantsBareSummary: false,
    merchantsMissingKyb: false,
    approvalsByDomainObject: false,
    backupsOmitWal: false,
    blankAttemptStatus: false,
    replaySuccessCountZero: false,
    unfilteredLinkList: false,
  };
}

interface RecordedRequest {
  plane: StubPlane;
  method: string;
  path: string;
  search: string;
  tokenChannel: string | null;
  tokenEmail: string | null;
}

interface StubState {
  config: StubConfig;
  requests: RecordedRequest[];
  tokens: Map<string, { channel: "admin" | "merchant"; email: string }>;
}

const stubState: StubState = {
  config: freshConfig(),
  requests: [],
  tokens: new Map(),
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function respondJson(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8" },
  });
}

function apiError(status: number, code: string, message = "stub error"): Response {
  return respondJson(status, { code, message });
}

function requireChannel(
  tokenInfo: { channel: "admin" | "merchant"; email: string } | undefined,
  channel: "admin" | "merchant",
): Response | null {
  if (!tokenInfo || tokenInfo.channel !== channel) {
    return apiError(401, "AUTH_INVALID", "The administrative session is invalid or expired");
  }
  return null;
}

function scenarioTimeout(): Record<string, unknown> {
  return {
    railCode: "edfali",
    gatewayCode: "edfali",
    enabled: true,
    overallFailureChancePercent: 100,
    phaseBreakdown: { submitFailWeight: 100, initiateFailWeight: 0, verifyFailWeight: 0 },
    failureModeWeights: { TIMEOUT_HANG_ABOVE_STEP_TTL: 100 },
    latencyMs: { min: 20, max: 120 },
  };
}

function scenarioHealthy(): Record<string, unknown> {
  return {
    railCode: "edfali",
    gatewayCode: "edfali",
    enabled: true,
    overallFailureChancePercent: 0,
    phaseBreakdown: { submitFailWeight: 40, initiateFailWeight: 0, verifyFailWeight: 0 },
    failureModeWeights: { TIMEOUT_HANG_ABOVE_STEP_TTL: 14 },
    latencyMs: { min: 20, max: 120 },
  };
}

function scenarioList(mode: "timeout" | "healthy"): Record<string, unknown>[] {
  const list: Record<string, unknown>[] = [mode === "healthy" ? scenarioHealthy() : scenarioTimeout()];
  for (const [gatewayCode, railCode] of Object.entries(EMULATED_PROVIDERS)) {
    if (gatewayCode === "edfali") continue;
    list.push({
      railCode, gatewayCode,
      enabled: true,
      overallFailureChancePercent: 0,
      phaseBreakdown: { submitFailWeight: 0 },
      failureModeWeights: {},
      latencyMs: { min: 20, max: 120 },
    });
  }
  return list;
}

function canonicalCaseRow(): Record<string, unknown> {
  return {
    id: CANONICAL_CASE_ID,
    caseRef: CANONICAL_CASE_REF,
    status: "IN_REVIEW",
    severity: "HIGH",
    confidential: true,
    subjectType: "PAYMENT_ATTEMPT",
    subjectId: "10be6c18-d37b-747e-8889-0000000137a4",
    subjectReference: CANONICAL_SUBJECT_REF,
    merchantName: CANONICAL_MERCHANT_NAME,
    ruleCode: "AML-SINGLE-LARGE-SYNTHV1",
    amount: "19530.0000",
    triggerReason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1",
    reviewerNotes: "private reviewer note DO-NOT-LEAK",
    evidence: [{ narrative: "confidential evidence narrative DO-NOT-LEAK" }],
    debugToken: "pg_test_SECRET_TOKEN_12345",
    holdJournalEntry: { id: "hold-1", refType: "ADJUSTMENT", refId: "hold-ref", description: "hold" },
  };
}

function attemptDetailBody(attemptId: string, config: StubConfig): Record<string, unknown> | null {
  if (attemptId === AT_AWAIT) {
    return {
      attempt: {
        id: attemptId,
        status: config.blankAttemptStatus ? "" : "AWAITING_CUSTOMER",
        env: "SANDBOX",
        feeBearer: "MERCHANT",
        settlementTarget: "MERCHANT_WALLET",
        providerSource: "EMULATED_FAKE_RAILS",
        providerEnvironment: "SANDBOX",
        requestedAmount: "125.0000",
        currency: "LYD",
        ledgerEntryId: null,
      },
      stepLogs: [{ phase: "INITIATE", httpStatus: 200, outcome: "OK" }],
      attemptGroup: { successCount: 0 },
    };
  }
  if (attemptId === AT_UNKNOWN) {
    return {
      attempt: {
        id: attemptId,
        status: "UNKNOWN",
        env: "SANDBOX",
        feeBearer: "MERCHANT",
        settlementTarget: "MERCHANT_WALLET",
        providerSource: "EMULATED_FAKE_RAILS",
        providerEnvironment: "SANDBOX",
        requestedAmount: "125.0000",
        currency: "LYD",
        ledgerEntryId: null,
        canonicalError: "MISSING_REQUIRED_OUTPUT: status, provider_reference",
        publicOutputs: {},
      },
      stepLogs: [{ phase: "SUBMIT", httpStatus: 504, outcome: "UNKNOWN" }],
      attemptGroup: { successCount: 0 },
    };
  }
  if (attemptId === AT_NOCHARGE) {
    return {
      attempt: {
        id: attemptId,
        status: "UNKNOWN",
        env: "SANDBOX",
        feeBearer: "MERCHANT",
        settlementTarget: "MERCHANT_WALLET",
        providerSource: "EMULATED_FAKE_RAILS",
        providerEnvironment: "SANDBOX",
        requestedAmount: "125.0000",
        currency: "LYD",
        ledgerEntryId: null,
        canonicalError: null,
        publicOutputs: {},
      },
      stepLogs: [],
      attemptGroup: { successCount: 0 },
    };
  }
  if (attemptId === AT_APPROVED) {
    return {
      attempt: {
        id: attemptId,
        status: "VERIFYING",
        env: "SANDBOX",
        feeBearer: "MERCHANT",
        settlementTarget: "MERCHANT_WALLET",
        providerSource: "EMULATED_FAKE_RAILS",
        providerEnvironment: "SANDBOX",
        requestedAmount: "125.0000",
        currency: "LYD",
        ledgerEntryId: null,
      },
      stepLogs: [],
      attemptGroup: { successCount: 0 },
    };
  }
  if (attemptId === AT_SUCCEEDED) {
    return {
      attempt: {
        id: attemptId,
        status: "SUCCEEDED",
        reference: "PA-SUCCEEDREF",
        linkId: LINK_ID,
        env: "SANDBOX",
        feeBearer: "MERCHANT",
        settlementTarget: "MERCHANT_WALLET",
        providerSource: "EMULATED_FAKE_RAILS",
        providerEnvironment: "SANDBOX",
        requestedAmount: "125.0000",
        currency: "LYD",
        ledgerEntryId: JOURNAL_ENTRY_ID,
        providerReference: "FK-EDFALI-TEST",
        canonicalError: null,
        publicOutputs: {},
      },
      stepLogs: [
        { phase: "INITIATE", httpStatus: 200, outcome: "OK" },
        { phase: "SUBMIT", httpStatus: 200, outcome: "OK" },
      ],
      attemptGroup: { successCount: config.replaySuccessCountZero ? 0 : 1 },
    };
  }
  if (attemptId === AT_VERIFYING) {
    return {
      attempt: {
        id: attemptId,
        status: "VERIFYING",
        env: "SANDBOX",
        feeBearer: "MERCHANT",
        settlementTarget: "MERCHANT_WALLET",
        providerSource: "EMULATED_FAKE_RAILS",
        providerEnvironment: "SANDBOX",
        requestedAmount: "125.0000",
        currency: "LYD",
        ledgerEntryId: null,
        canonicalError: null,
        publicOutputs: {},
      },
      stepLogs: [
        { phase: "VERIFY", httpStatus: 200, outcome: "VERIFYING" },
        { phase: "SUBMIT", httpStatus: 504, outcome: "UNKNOWN" },
      ],
      attemptGroup: { successCount: 0 },
    };
  }
  return null;
}

function journalDetailBody(): Record<string, unknown> {
  return {
    id: JOURNAL_ENTRY_ID,
    balanced: true,
    totalDebit: "126.5000",
    totalCredit: "126.5000",
    description: "Platform-held confirmation with gateway fee accrual",
    lines: [
      { direction: "DEBIT", amount: "125.0000", glAccount: { accountType: "GATEWAY_CLEARING" } },
      { direction: "DEBIT", amount: "1.5000", glAccount: { accountType: "GATEWAY_FEE_EXPENSE" } },
      { direction: "CREDIT", amount: "121.2500", glAccount: { accountType: "MERCHANT_WALLET" } },
      { direction: "CREDIT", amount: "3.7500", glAccount: { accountType: "PLATFORM_INCOME" } },
      { direction: "CREDIT", amount: "1.5000", glAccount: { accountType: "GATEWAY_FEE_ACCRUAL" } },
    ],
  };
}

function backupsOverviewBody(config: StubConfig): Record<string, unknown> {
  const drill = {
    id: "drill-1",
    status: "PASSED",
    startedAt: "2026-12-20T12:51:00.000Z",
    balanceMismatches: 0,
    auditBrokenLinks: 0,
    doubleEntryDrift: "0.0000",
    checks: {
      doubleEntry: { ok: true },
      balanceParity: { ok: true },
      auditChain: { ok: true },
      objectStorage: { ok: true, detail: "10/10 sampled objects" },
    },
  };
  const backups = [
    {
      id: "backup-full-1",
      kind: "full",
      status: "PASSED",
      startedAt: "2026-12-20T12:47:00.000Z",
      errorMessage: "",
    },
    {
      id: "backup-delta-1",
      kind: "delta",
      status: "FAILED",
      startedAt: "2026-12-22T07:33:19.000Z",
      errorMessage:
        'a delta backup needs summarize_wal = on on the postgres_core cluster (it is "off"); enable it',
    },
  ];
  const overview: Record<string, unknown> = {
    configured: true,
    daemonReachable: true,
    healthy: true,
    engineMode: "pg-native",
    targets: [
      { id: "local-repo", healthy: true },
      { id: "postgres-primary", healthy: true },
      { id: "wal-stream-postgres_core", healthy: true },
    ],
    backups,
    latestDrill: drill,
    drills: [drill],
  };
  if (!config.backupsOmitWal) {
    overview.wal = { archiveLagSeconds: 0, lagBytes: 0 };
    overview.walArchiveHealthy = true;
  }
  return overview;
}

function backupsCatalogBody(): Record<string, unknown> {
  const overview = backupsOverviewBody(freshConfig());
  return { runs: overview.backups, drills: overview.drills };
}

function handleAdmin(url: URL, method: string, req: Request, tokenInfo: { channel: "admin" | "merchant"; email: string } | undefined, body: unknown): Response {
  const config = stubState.config;
  const pathname = url.pathname;
  if (method === "POST" && pathname === "/api/v1/admin/auth/login") {
    const identifier = isRecord(body) && typeof body.identifier === "string" ? body.identifier : "";
    const password = isRecord(body) && typeof body.password === "string" ? body.password : "";
    const key = EMAIL_PASSWORD_KEY[identifier];
    const isAdminEmail =
      identifier === EMAILS.verifier || identifier === EMAILS.datalab || identifier === EMAILS.operator;
    const valid = key !== undefined && isAdminEmail && password === TEST_SECRETS[key];
    if (!valid) return apiError(401, "AUTH_INVALID", "invalid credentials");
    const token = `tok_admin_${identifier}`;
    stubState.tokens.set(token, { channel: "admin", email: identifier });
    return respondJson(200, { token, expiresInSeconds: 3600, userInfo: { email: identifier } });
  }
  if (!pathname.startsWith("/api/v1/admin/")) return apiError(404, "NOT_FOUND", "no admin route");
  const authError = requireChannel(tokenInfo, "admin");
  if (authError) return authError;
  const email = tokenInfo?.email ?? "";

  if (method === "GET" && pathname === "/api/v1/admin/auth/me") {
    if (email === EMAILS.operator) {
      return respondJson(200, {
        principal: { role: "OPERATOR", authorities: [...OPERATOR_AUTHORITIES] },
      });
    }
    return respondJson(200, {
      principal: { role: "OPERATOR", authorities: [...OPERATOR_AUTHORITIES] },
    });
  }

  if (method === "GET" && pathname === "/api/v1/admin/sandbox/overview") {
    return respondJson(200, {
      plane: config.overviewPlane,
      fakeRails: { ok: true },
      reference: { rails: 20, gateways: 20, routes: 20, ready: true },
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/sandbox/fake-rails/scenarios") {
    const scenarios = scenarioList(config.scenarioMode);
    if (config.duplicateProvider) scenarios[1] = scenarios[0]!;
    return respondJson(200, { rails: [], scenarios });
  }
  if (method === "GET" && pathname === "/api/v1/admin/sandbox/fake-rails/transactions") {
    const reference = url.searchParams.get("reference") ?? "";
    let rows: Array<Record<string, unknown>> = [];
    if (reference.includes("NOCHARGE")) {
      rows = [
        {
          id: "tx-nocharge",
          our_reference: "PA-NOCHARGEREF-1",
          status: "AWAITING_ACTION",
          held_amount_lyd: "125.0000",
          settled_amount_lyd: null,
        },
      ];
    } else if (reference.includes("APPROVE")) {
      rows = [
        {
          id: "tx-approved",
          our_reference: "PA-APPROVEREF-1",
          status: "PAID",
          held_amount_lyd: null,
          settled_amount_lyd: "125.0000",
        },
      ];
    } else if (reference.includes("SUCCEED")) {
      rows = [
        {
          id: "tx-succeeded",
          our_reference: "PA-SUCCEEDREF-1",
          status: "PAID",
          held_amount_lyd: null,
          settled_amount_lyd: "125.0000",
        },
      ];
    }
    return respondJson(200, { total: rows.length, rows, plane: "SANDBOX" });
  }
  const attemptMatch = /^\/api\/v1\/admin\/sandbox\/mirror\/attempts\/([^/]+)$/.exec(pathname);
  if (method === "GET" && attemptMatch) {
    const attemptId = decodeURIComponent(attemptMatch[1] ?? "");
    const detail = attemptDetailBody(attemptId, config);
    if (detail === null) return apiError(404, "PAYMENT_ATTEMPT_NOT_FOUND", "missing attempt");
    return respondJson(200, detail);
  }
  if (method === "GET" && pathname === "/api/v1/admin/sandbox/mirror/finance/journal-entries") {
    const search = url.searchParams.get("search") ?? "";
    if (search === AT_SUCCEEDED) {
      return respondJson(200, {
        total: 1,
        journalEntries: [{ id: JOURNAL_ENTRY_ID, refId: AT_SUCCEEDED }],
      });
    }
    return respondJson(200, { total: 0, journalEntries: [] });
  }
  if (method === "GET" && pathname.startsWith("/api/v1/admin/sandbox/mirror/finance/journal-entries/")) {
    return respondJson(200, journalDetailBody());
  }

  if (pathname.startsWith("/api/v1/admin/aml/")) {
    if (email === EMAILS.operator && !config.operatorAmlAllowed) {
      return respondJson(403, {
        code: "EDGE_AUTHORITY_DENIED",
        message: "The supplied administrative session does not carry the required authority",
        details: { required: ["COMPLIANCE", "MLRO", "aml:read", "aml:write"] },
      });
    }
    if (email === EMAILS.operator && config.operatorAmlAllowed) {
      return respondJson(200, { cases: [], total: 0, page: 1, pageSize: 5 });
    }
    if (method === "GET" && pathname === "/api/v1/admin/aml/cases") {
      const search = url.searchParams.get("search") ?? "";
      if (search.length > 0 && !config.amlSearchSupported) {
        return respondJson(200, { cases: [], total: 0, page: 1, pageSize: 50 });
      }
      return respondJson(200, {
        cases: [canonicalCaseRow()],
        total: 1,
        page: Number(url.searchParams.get("page") ?? "1") || 1,
        pageSize: Number(url.searchParams.get("pageSize") ?? "50") || 50,
      });
    }
    const detailMatch = /^\/api\/v1\/admin\/aml\/cases\/([^/]+)$/.exec(pathname);
    if (method === "GET" && detailMatch) {
      const id = decodeURIComponent(detailMatch[1] ?? "");
      if (id !== CANONICAL_CASE_ID) return apiError(404, "AML_CASE_NOT_FOUND", "case not found");
      return respondJson(200, { case: canonicalCaseRow() });
    }
    if (method === "GET" && pathname === "/api/v1/admin/aml/rules") {
      return respondJson(200, { rules: [], total: 0 });
    }
    if (method === "GET" && pathname === "/api/v1/admin/aml/reports") {
      return respondJson(200, { reports: [{ id: "report-1" }], total: 1, page: 1, pageSize: 10 });
    }
    if (method === "GET" && pathname === "/api/v1/admin/aml/reports/summary") {
      return respondJson(200, { total: 1, drafts: 1 });
    }
    return apiError(404, "NOT_FOUND", "no aml route");
  }

  if (method === "GET" && pathname === "/api/v1/admin/operator-cases/summary") {
    return respondJson(200, {
      summary: { total: 5, open: 2, inProgress: 1, pendingChecker: 0, resolved: 2, byState: { OPEN: 2 } },
    });
  }
  if (pathname.startsWith("/api/v1/admin/operator-cases/")) {
    return respondJson(404, { code: "OPERATOR_CASE_NOT_FOUND", message: "The operator case does not exist" });
  }

  if (method === "GET" && pathname === "/api/v1/admin/object-storage/summary") {
    return respondJson(200, {
      health: { ok: true, mode: "REMOTE_MTLS" },
      activeKekVersion: 1,
      totalObjects: 608,
      countsByStatus: { ACTIVE: 608 },
      activeLocksCount: 608,
      legalHoldCount: 0,
      quarantinePendingCount: 0,
      scrubErrorsCount: 0,
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/object-storage/objects") {
    return respondJson(200, { objects: [], total: 0, page: 1, pageSize: 5 });
  }
  if (method === "GET" && pathname === "/api/v1/admin/object-storage/access-logs") {
    return respondJson(200, { accessLogs: [], total: 0, page: 1, pageSize: 5 });
  }
  if (method === "GET" && pathname === "/api/v1/admin/system/backups/overview") {
    return respondJson(200, backupsOverviewBody(config));
  }
  if (method === "GET" && pathname === "/api/v1/admin/system/backups/catalog") {
    return respondJson(200, backupsCatalogBody());
  }
  if (method === "GET" && pathname === "/api/v1/admin/system/jobs-outbox/summary") {
    return respondJson(200, {
      unpublishedOutbox: 0,
      auditOutboxQueued: 0,
      jobs24h: { queued: 0, running: 0, succeeded: 0, failed: 0 },
      failedNotifications: 1,
      ledger: { shards: 4, shardsBehind: 0 },
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/routes/summary") {
    return respondJson(200, {
      total: 20,
      byStatus: { ACTIVE: 20 },
      byHealth: { HEALTHY: 20 },
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/routes") {
    return respondJson(200, {
      routes: [
        {
          id: "route-1",
          status: "ACTIVE",
          effectiveHealthState: "HEALTHY",
          gatewayHealthState: "HEALTHY",
          blockedByGateway: false,
        },
      ],
      total: 20,
      page: 1,
      pageSize: 30,
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/merchants/summary") {
    if (config.merchantsBareSummary) return respondJson(200, { total: 66 });
    return respondJson(200, { summary: { total: 66, byStatus: { ACTIVE: 43 } } });
  }
  if (method === "GET" && pathname === "/api/v1/admin/merchants") {
    const row: Record<string, unknown> = {
      id: "merchant-dev",
      tradeName: "Development Test Merchant",
      status: "ACTIVE",
    };
    if (!config.merchantsMissingKyb) row.kybStatus = "VERIFIED";
    return respondJson(200, { merchants: [row], total: 1, page: 1, pageSize: 100 });
  }
  if (method === "GET" && pathname === "/api/v1/admin/transactions/summary") {
    return respondJson(200, { total24h: 1, settled24h: 0, failed24h: 1 });
  }
  if (method === "GET" && (pathname === "/api/v1/admin/transactions" || pathname === "/api/v1/admin/sandbox/mirror/transactions")) {
    const linkId = url.searchParams.get("linkId");
    if (linkId !== null) {
      if (config.unfilteredLinkList) {
        return respondJson(200, {
          transactions: [{ id: AT_SUCCEEDED }, { id: "other-attempt" }],
          total: 2,
          page: 1,
          pageSize: 20,
        });
      }
      if (linkId === LINK_ID) {
        return respondJson(200, {
          transactions: [{ id: AT_SUCCEEDED }],
          total: 1,
          page: 1,
          pageSize: 20,
        });
      }
      return respondJson(200, { transactions: [], total: 0, page: 1, pageSize: 20 });
    }
    return respondJson(200, {
      transactions: [{ id: "tx-1" }],
      total: 10,
      page: 1,
      pageSize: 1,
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/finance/journal-entries") {
    return respondJson(200, {
      journalEntries: [{ id: MAIN_JOURNAL_ENTRY_ID }],
      total: 1,
      page: 1,
      pageSize: 1,
    });
  }
  if (method === "GET" && pathname === `/api/v1/admin/finance/journal-entries/${MAIN_JOURNAL_ENTRY_ID}`) {
    return respondJson(200, {
      balanced: true,
      totalDebit: "31.0000",
      totalCredit: "31.0000",
      lines: [],
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/cashouts/summary") {
    return respondJson(200, { totalOpen: 2, pendingCount: 1 });
  }
  if (method === "GET" && pathname === "/api/v1/admin/cashouts") {
    return respondJson(200, {
      cashouts: [{ id: "cashout-1" }],
      total: 10,
      page: 1,
      pageSize: 1,
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/approvals/summary") {
    return respondJson(200, {
      totalPending: 5,
      byState: { PENDING_REVIEW: 5 },
      byDomain: config.approvalsByDomainObject
        ? { FINANCE: 5 }
        : [{ domain: "FINANCE", count: 5 }],
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/settings") {
    return respondJson(200, { settings: [{ key: "example.setting" }] });
  }
  if (method === "GET" && pathname === "/api/v1/admin/config/v1/definitions") {
    return respondJson(200, { definitions: [] });
  }
  if (method === "GET" && pathname === "/api/v1/admin/feature-flags") {
    return respondJson(200, { flags: [] });
  }
  if (method === "GET" && pathname === "/api/v1/admin/workers/v1") {
    return respondJson(200, { workers: [] });
  }
  if (method === "GET" && pathname === "/api/v1/admin/settings/communication/status") {
    return respondJson(200, {
      status: {
        email: { enabled: true, configured: true },
        sms: { enabled: false, configured: false },
      },
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/users") {
    return respondJson(200, {
      users: [
        {
          id: "user-operator",
          email: EMAILS.operator,
          role: "OPERATOR",
          effectiveAuthorities: [...OPERATOR_AUTHORITIES],
        },
      ],
      total: 1,
      page: 1,
      pageSize: 5,
    });
  }
  if (method === "GET" && pathname === "/api/v1/admin/academy/progress") {
    return respondJson(200, { progress: {}, rev: 0 });
  }
  return apiError(404, "NOT_FOUND", "no admin stub route");
}

function handleMerchant(plane: "merchant", url: URL, method: string, tokenInfo: { channel: "admin" | "merchant"; email: string } | undefined, body: unknown): Response {
  const pathname = url.pathname;
  if (method === "POST" && pathname === "/api/v1/merchant/auth/login") {
    const identifier = isRecord(body) && typeof body.identifier === "string" ? body.identifier : "";
    const password = isRecord(body) && typeof body.password === "string" ? body.password : "";
    if (
      identifier !== EMAILS.caseBOwner ||
      password !== TEST_SECRETS.UAT_CASE_B_OWNER_PASSWORD
    ) {
      return apiError(401, "AUTH_INVALID", "invalid credentials");
    }
    const token = `tok_merchant_${identifier}`;
    stubState.tokens.set(token, { channel: "merchant", email: identifier });
    return respondJson(200, { token, expiresInSeconds: 3600, userInfo: { email: identifier } });
  }
  if (!pathname.startsWith("/api/v1/merchant/")) {
    return respondJson(404, { code: "NOT_FOUND", message: `No route matches ${method} ${pathname}` });
  }
  const authError = requireChannel(tokenInfo, "merchant");
  if (authError) return authError;
  if (method === "GET" && pathname === "/api/v1/merchant/payments") {
    return respondJson(200, {
      payments: [
        {
          id: "payment-1",
          reference: CANONICAL_SUBJECT_REF,
          status: "CREATED",
          substatus: "AML_HOLD",
          customerLabel: "094****863",
          merchantId: CANONICAL_MERCHANT_ID,
          railCode: "mpgs",
          amount: "19530.0000",
        },
      ],
      total: 1,
      page: 1,
      pageSize: 200,
    });
  }
  return respondJson(404, { code: "NOT_FOUND", message: `No route matches ${method} ${pathname}` });
}

function handleCheckout(url: URL, method: string): Response {
  const pathname = url.pathname;
  if (method === "GET") {
    const logsMatch = /^\/api\/v1\/pay\/([^/]+)\/logs\/([^/]+)$/.exec(pathname);
    if (logsMatch) {
      const attemptId = decodeURIComponent(logsMatch[2] ?? "");
      const statuses: Record<string, string> = {
        [AT_AWAIT]: "AWAITING_CUSTOMER",
        [AT_UNKNOWN]: "UNKNOWN",
        [AT_NOCHARGE]: "UNKNOWN",
        [AT_APPROVED]: "VERIFYING",
        [AT_SUCCEEDED]: "SUCCEEDED",
        [AT_VERIFYING]: "VERIFYING",
      };
      const status = statuses[attemptId];
      if (!status) return apiError(404, "PAYMENT_ATTEMPT_NOT_FOUND", "attempt not found");
      return respondJson(200, { attemptId, status });
    }
    const payMatch = /^\/api\/v1\/pay\/([^/]+)$/.exec(pathname);
    if (payMatch) {
      const key = decodeURIComponent(payMatch[1] ?? "");
      const known = key === "PLSYNTHV0000519" || key === "sbx_TESTLINKAB" || key.startsWith("sbx_TEST");
      if (!known) {
        return apiError(404, "PAYMENT_LINK_NOT_FOUND", "The payment link does not exist");
      }
      return respondJson(200, {
        linkKey: key,
        env: "SANDBOX",
        executionPlane: "SANDBOX",
        testMode: true,
        amount: "125.0000",
        currency: "LYD",
        status: "PENDING",
        visibleRails: [{ code: "edfali", name: "Edfali" }],
      });
    }
  }
  return apiError(404, "NOT_FOUND", "no checkout stub route");
}

async function handleStub(plane: StubPlane, req: Request): Promise<Response> {
  const url = new URL(req.url);
  const method = req.method.toUpperCase();
  let body: unknown = null;
  if (method !== "GET" && method !== "HEAD") {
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
    method,
    path: url.pathname,
    search: url.search,
    tokenChannel: tokenInfo?.channel ?? null,
    tokenEmail: tokenInfo?.email ?? null,
  });
  if (plane === "admin") return handleAdmin(url, method, req, tokenInfo, body);
  if (plane === "merchant") return handleMerchant("merchant", url, method, tokenInfo, body);
  return handleCheckout(url, method);
}

let adminStub: ReturnType<typeof Bun.serve>;
let merchantStub: ReturnType<typeof Bun.serve>;
let checkoutStub: ReturnType<typeof Bun.serve>;
let portalStub: ReturnType<typeof Bun.serve>;
let main: UatServerInstance;
let tempDir: string;
let dbPath: string;
let closedBaseUrl = "";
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

function saveEnv(key: string): void {
  if (!savedEnv.has(key)) savedEnv.set(key, process.env[key]);
}

function restoreBaseEnv(): void {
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
  process.env.UAT_LAB_MERCHANT_ID = "0192f6a0-1111-7111-8111-111111111111";
  process.env.UAT_ADMIN_API = adminStub.url.toString();
  process.env.UAT_MERCHANT_API = merchantStub.url.toString();
  process.env.UAT_CHECKOUT_API = checkoutStub.url.toString();
  process.env.UAT_ADMIN_PORTAL_URL = portalStub.url.toString();
  process.env.UAT_MERCHANT_PORTAL_URL = portalStub.url.toString();
  process.env.UAT_CHECKOUT_PORTAL_URL = portalStub.url.toString();
  process.env.UAT_FAKE_RAILS_PORTAL_URL = portalStub.url.toString();
}

beforeAll(() => {
  for (const key of MANAGED_ENV) saveEnv(key);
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
  portalStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: () =>
      new Response("<!doctype html><html><head><title>stub</title></head><body>portal</body></html>", {
        status: 200,
        headers: { "content-type": "text/html; charset=utf-8" },
      }),
  });
  const closedStub = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: () => new Response("closed"),
  });
  closedBaseUrl = closedStub.url.toString();
  closedStub.stop(true);
  restoreBaseEnv();
  tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-l5-verifiers-"));
  dbPath = path.join(tempDir, "uat-studio.sqlite");
  main = createUatServer({ port: 0, dbPath });
});

afterAll(() => {
  main.stop();
  adminStub.stop(true);
  merchantStub.stop(true);
  checkoutStub.stop(true);
  portalStub.stop(true);
  for (const [key, value] of savedEnv) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
  fs.rmSync(tempDir, { recursive: true, force: true });
});

beforeEach(() => {
  stubState.config = freshConfig();
  stubState.requests.length = 0;
  stubState.tokens.clear();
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
    csrf?: boolean;
  } = {},
): Promise<{ status: number; json: any; text: string }> {
  const method = options.method ?? "GET";
  const headers: Record<string, string> = {};
  if (options.session) {
    headers.cookie = `uat_sid=${options.session.sid}`;
    if (method !== "GET" && method !== "HEAD" && options.csrf !== false) {
      headers["x-pg-uat-csrf"] = options.session.csrf;
    }
  }
  let body: string | undefined;
  if (options.body !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(options.body);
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

function ctxWithLink(link: string | null = "sbx_TESTLINKAB"): VerifierContext {
  return {
    clients: createReadOnlyClients({ readOnly: true }),
    lastPreparedLinkKey: link,
    now: new Date("2026-12-23T10:00:00.000Z"),
  };
}

const SHAPE_PARAMS: Record<string, Record<string, string>> = {
  "case-a-ready": { linkKey: "sbx_TESTLINKAB" },
  "case-a-initiate": { linkKey: "sbx_TESTLINKAB", attemptId: AT_AWAIT, reference: "PA-AWAITREF" },
  "case-a-timeout": { linkKey: "sbx_TESTLINKAB", attemptId: AT_UNKNOWN, reference: "PA-UNKNOWNREF" },
  "case-a-no-charge": { attemptId: AT_NOCHARGE, reference: "PA-NOCHARGEREF" },
  "case-a-bank-approve": { attemptId: AT_APPROVED, reference: "PA-APPROVEREF" },
  "case-a-resolved": { attemptId: AT_SUCCEEDED },
  "case-a-replay": { attemptId: AT_SUCCEEDED, reference: "PA-SUCCEEDREF" },
};

function assertResultShape(
  result: any,
  checkId: string,
  expectedStatus?: string,
): void {
  expect(result).toBeTruthy();
  expect(result.checkId).toBe(checkId);
  expect(["PASSED", "FAILED", "BLOCKED", "NOT_VERIFIED"]).toContain(result.status);
  if (expectedStatus) expect(result.status).toBe(expectedStatus);
  expect(Array.isArray(result.observed)).toBe(true);
  expect(result.observed.length).toBeGreaterThan(0);
  expect(Array.isArray(result.expected)).toBe(true);
  expect(result.expected.length).toBeGreaterThan(0);
  expect(JSON.stringify(result.expected)).toBe(JSON.stringify(VERIFIER_SPECS[checkId]?.expected ?? []));
  expect(Array.isArray(result.evidence)).toBe(true);
  expect(result.evidence.length).toBeGreaterThan(0);
  const portalOrigin = new URL(portalStub.url.toString()).origin;
  for (const row of result.evidence) {
    expect(typeof row.label).toBe("string");
    expect(row.label.trim().length).toBeGreaterThan(0);
    expect(typeof row.target).toBe("string");
    expect(row.target.trim().length).toBeGreaterThan(0);
    const targetOk =
      row.target.startsWith("/api/v1/admin/") ||
      row.target.startsWith("/api/v1/merchant/") ||
      row.target.startsWith("/api/v1/pay/") ||
      row.target.startsWith(portalOrigin);
    expect(targetOk).toBe(true);
    expect(typeof row.summary).toBe("string");
    expect(row.summary.trim().length).toBeGreaterThan(0);
    expect(row.httpStatus === null || typeof row.httpStatus === "number").toBe(true);
  }
  expect(typeof result.checkedAt).toBe("string");
  expect(result.checkedAt.endsWith("Z")).toBe(true);
  expect(Number.isFinite(Date.parse(result.checkedAt))).toBe(true);
  if (result.status === "PASSED") {
    expect(result.reason).toBeNull();
    expect(result.fixHint).toBeNull();
  } else {
    expect(typeof result.reason).toBe("string");
    expect(result.reason.length).toBeGreaterThan(0);
    expect(typeof result.fixHint).toBe("string");
    expect(result.fixHint.length).toBeGreaterThan(0);
  }
}

describe("verifier catalog and result shape", () => {
  test("catalog exposes all 40 ids with exact expected lines", async () => {
    expect(VERIFIER_IDS.length).toBe(40);
    expect(new Set(VERIFIER_IDS).size).toBe(40);
    const session = await bootstrap();
    const res = await apiCall("/api/verify/catalog", { session });
    expect(res.status).toBe(200);
    const checks = res.json.checks as Array<{ checkId: string; expected: string[] }>;
    expect(checks.length).toBe(40);
    expect(checks.map((entry) => entry.checkId)).toEqual([...VERIFIER_IDS].sort());
    for (const entry of checks) {
      expect(JSON.stringify(entry.expected)).toBe(JSON.stringify(VERIFIER_SPECS[entry.checkId]?.expected ?? []));
    }
  });

  test("every one of the 40 checks returns a complete VerificationResult against the stub", async () => {
    const ctx = ctxWithLink();
    const serializedResults: string[] = [];
    for (const checkId of VERIFIER_IDS) {
      stubState.config = freshConfig();
      stubState.config.scenarioMode = checkId === "case-a-healthy-scenario" ? "healthy" : "timeout";
      const params = SHAPE_PARAMS[checkId] ?? {};
      const result = await runVerifier(checkId, params, ctx);
      assertResultShape(result, checkId, checkId === "a13-limits" ? "NOT_VERIFIED" : "PASSED");
      serializedResults.push(JSON.stringify(result));
    }
    const all = serializedResults.join("\n");
    for (const secret of Object.values(TEST_SECRETS)) {
      expect(all.includes(secret)).toBe(false);
    }
    expect(all.includes("Bearer ")).toBe(false);
    expect(all.includes("AML_RULE:")).toBe(false);
    expect(all.includes("DO-NOT-LEAK")).toBe(false);
    expect(all.includes("pg_test_")).toBe(false);
    expect(all.includes("eyJ")).toBe(false);
  });

  test("datalab-case-b-ready observed lines and evidence summaries avoid confidential substrings", async () => {
    const result = await runVerifier("datalab-case-b-ready", {}, ctxWithLink());
    assertResultShape(result, "datalab-case-b-ready", "PASSED");
    const observedAndEvidence = [
      ...result.observed,
      ...result.evidence.map((row) => row.summary),
    ]
      .join("\n")
      .toLowerCase();
    for (const forbidden of [
      "triggerreason",
      "reviewernotes",
      "trigger_reason",
      "reviewer_notes",
      "amount",
      "severity",
      "aml_rule:",
    ]) {
      expect(observedAndEvidence.includes(forbidden)).toBe(false);
    }
  });

  test("case-b canonical lookup falls back to full page scan before search exists", async () => {
    stubState.config.amlSearchSupported = false;
    const lookup = await runVerifier("case-b-lookup", {}, ctxWithLink());
    assertResultShape(lookup, "case-b-lookup", "PASSED");
    expect(lookup.observed.join(" ")).toContain("full page scan");
    const list = await runVerifier("case-b-reviewer-list", {}, ctxWithLink());
    assertResultShape(list, "case-b-reviewer-list", "FAILED");
    expect(list.reason).toBe(
      "The authorised compliance session did not find AML-00021565 as IN_REVIEW, HIGH, AML-SINGLE-LARGE-SYNTHV1, 19530.0000, or case-ref search returned no row.",
    );
  });
});

describe("verify API validation and status mapping", () => {
  test("unknown checkId, disallowed param, top-level param and invalid values", async () => {
    const session = await bootstrap();
    const unknown = await apiCall("/api/verify/not-a-real-check", { method: "POST", session, body: {} });
    expect(unknown.status).toBe(404);
    expect(unknown.json.code).toBe("VERIFIER_NOT_FOUND");

    const disallowed = await apiCall("/api/verify/case-a-ready", {
      method: "POST",
      session,
      body: { params: { url: "http://evil.example" } },
    });
    expect(disallowed.status).toBe(400);
    expect(disallowed.json.code).toBe("INVALID_PARAMS");
    expect(disallowed.json.message).toBe("Invalid parameter: url.");

    const topLevel = await apiCall("/api/verify/case-a-ready", {
      method: "POST",
      session,
      body: { linkKey: "sbx_whatever" },
    });
    expect(topLevel.status).toBe(400);
    expect(topLevel.json.code).toBe("INVALID_PARAMS");
    expect(topLevel.json.message).toBe("Invalid parameter: linkKey.");

    const nonString = await apiCall("/api/verify/case-a-ready", {
      method: "POST",
      session,
      body: { params: { linkKey: 123 } },
    });
    expect(nonString.status).toBe(400);
    expect(nonString.json.code).toBe("INVALID_PARAMS");

    const tooLong = await apiCall("/api/verify/case-a-ready", {
      method: "POST",
      session,
      body: { params: { linkKey: "x".repeat(257) } },
    });
    expect(tooLong.status).toBe(400);
    expect(tooLong.json.code).toBe("INVALID_PARAMS");

    const badParams = await apiCall("/api/verify/case-a-ready", {
      method: "POST",
      session,
      body: { params: "nope" },
    });
    expect(badParams.status).toBe(400);
    expect(badParams.json.code).toBe("INVALID_PARAMS");
  });

  test("missing required parameter returns HTTP 200 FAILED with exact reason for every required param", async () => {
    const session = await bootstrap();
    let checked = 0;
    for (const checkId of VERIFIER_IDS) {
      const spec = VERIFIER_SPECS[checkId];
      if (!spec || spec.requiredParams.length === 0) continue;
      for (const missingName of spec.requiredParams) {
        const params: Record<string, string> = {};
        for (const name of spec.requiredParams) {
          if (name !== missingName) params[name] = `value-${name}`;
        }
        const before = stubState.requests.length;
        const res = await apiCall(`/api/verify/${checkId}`, {
          method: "POST",
          session,
          body: { params },
        });
        checked += 1;
        expect(res.status).toBe(200);
        expect(res.json.status).toBe("FAILED");
        expect(res.json.reason).toBe(`Missing required parameter: ${missingName}.`);
        expect(res.json.fixHint).toBe(
          `Enter ${missingName} from the case walk and press Check now again.`,
        );
        expect(JSON.stringify(res.json.expected)).toBe(JSON.stringify(spec.expected));
        expect(res.json.observed.length).toBeGreaterThan(0);
        expect(res.json.evidence.length).toBeGreaterThan(0);
        expect(stubState.requests.length).toBe(before);
      }
    }
    expect(checked).toBeGreaterThanOrEqual(9);
  });

  test("absent optional params are accepted and no-prepared case-a-ready fails honestly", async () => {
    const session = await bootstrap();
    const initiate = await apiCall("/api/verify/case-a-initiate", {
      method: "POST",
      session,
      body: { params: { linkKey: "sbx_TESTLINKAB", attemptId: AT_AWAIT } },
    });
    expect(initiate.status).toBe(200);
    expect(initiate.json.status).toBe("PASSED");

    const noPrepared = await apiCall("/api/verify/case-a-ready", {
      method: "POST",
      session,
      body: {},
    });
    expect(noPrepared.status).toBe(200);
    expect(noPrepared.json.status).toBe("FAILED");
    expect(noPrepared.json.reason).toBe(
      "Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link.",
    );
    expect(noPrepared.json.observed.join(" ")).toContain(
      "No prepared link key in this session; paste your sbx_ link key or run Data Lab prepare-case-a.",
    );

    const direct = await runVerifier("case-a-ready", {}, ctxWithLink("sbx_TESTLINKAB"));
    assertResultShape(direct, "case-a-ready", "PASSED");
  });

  test("VERIFYING attempt maps to FAILED with the exact poll-race reason", async () => {
    const session = await bootstrap();
    const res = await apiCall("/api/verify/case-a-timeout", {
      method: "POST",
      session,
      body: {
        params: {
          linkKey: "sbx_TESTLINKAB",
          attemptId: AT_VERIFYING,
          reference: "PA-VERIFYREF",
        },
      },
    });
    expect(res.status).toBe(200);
    expect(res.json.status).toBe("FAILED");
    expect(res.json.reason).toBe(
      "attempt is VERIFYING: the poll-race fix from WP-08 is not deployed or a concurrent inquiry won.",
    );
    expect(res.json.fixHint).toBe(
      "Rerun Action 2 on a fresh Sandbox link after WP-08 is deployed; do not resend confirm.",
    );
    assertResultShape(res.json, "case-a-timeout", "FAILED");
  });

  test("a13-limits is always NOT_VERIFIED with the exact reason and calls no product endpoint", async () => {
    const session = await bootstrap();
    const before = stubState.requests.length;
    const res = await apiCall("/api/verify/a13-limits", { method: "POST", session, body: {} });
    expect(res.status).toBe(200);
    expect(res.json.status).toBe("NOT_VERIFIED");
    expect(res.json.reason).toBe(
      "Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are not available on this single test host.",
    );
    expect(res.json.fixHint).toBe(
      "Review the single-host limits on /notes and in A13 Action 6; do not claim two-host recovery from this one host.",
    );
    expect(stubState.requests.length).toBe(before);
    assertResultShape(res.json, "a13-limits", "NOT_VERIFIED");
    const direct = await runVerifier("a13-limits", {}, ctxWithLink());
    expect(direct.status).toBe("NOT_VERIFIED");
    expect(direct.reason).toBe(res.json.reason);
  });

  test("operator-denied fails if any AML call returns 200", async () => {
    stubState.config.operatorAmlAllowed = true;
    const session = await bootstrap();
    const res = await apiCall("/api/verify/case-b-operator-denied", {
      method: "POST",
      session,
      body: {},
    });
    expect(res.status).toBe(200);
    expect(res.json.status).toBe("FAILED");
    expect(res.json.reason).toBe(
      "An AML call did not return 403 EDGE_AUTHORITY_DENIED with the required array or operator-cases did not return 404 OPERATOR_CASE_NOT_FOUND.",
    );
    assertResultShape(res.json, "case-b-operator-denied", "FAILED");
    stubState.config.operatorAmlAllowed = false;
    const passed = await runVerifier("case-b-operator-denied", {}, ctxWithLink());
    assertResultShape(passed, "case-b-operator-denied", "PASSED");
  });

  test("status mapping: missing credential, network failure, plane mismatch and 404 link", async () => {
    const savedVerifierPassword = process.env.UAT_VERIFIER_PASSWORD;
    try {
      delete process.env.UAT_VERIFIER_PASSWORD;
      const missing = await runVerifier("area-a01-jobs-outbox", {}, ctxWithLink());
      expect(missing.status).toBe("BLOCKED");
      expect(missing.reason).toBe("Missing server credential: UAT_VERIFIER_PASSWORD.");
      expect(missing.fixHint).toBe(
        "Ask the operator to deploy the UAT service with LoadCredential uat_verifier_password.",
      );
    } finally {
      process.env.UAT_VERIFIER_PASSWORD = savedVerifierPassword;
    }

    const savedAdminApi = process.env.UAT_ADMIN_API;
    try {
      process.env.UAT_ADMIN_API = closedBaseUrl;
      const network = await runVerifier("area-a01-jobs-outbox", {}, ctxWithLink());
      expect(network.status).toBe("BLOCKED");
      expect(network.reason).toMatch(
        /^The product endpoint \/api\/v1\/admin\/system\/jobs-outbox\/summary could not be reached: .+\.$/,
      );
      expect(network.fixHint).toBe(
        "Check the admin edge service on 127.0.0.1 and press Check now again.",
      );
    } finally {
      process.env.UAT_ADMIN_API = savedAdminApi;
    }

    stubState.config.overviewPlane = "LIVE";
    const plane = await runVerifier("datalab-credentials", {}, ctxWithLink());
    expect(plane.status).toBe("BLOCKED");
    expect(plane.reason).toBe(
      "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.",
    );
    expect(plane.fixHint).toBe("Check the Sandbox core on port 4005 and the admin edge sandbox pool.");
    stubState.config.overviewPlane = "SANDBOX";

    const missingLink = await runVerifier(
      "case-a-ready",
      { linkKey: "sbx_doesnotexist000000000000" },
      ctxWithLink(null),
    );
    expect(missingLink.status).toBe("FAILED");
    expect(missingLink.reason).toBe(
      "Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link.",
    );
  });

  test("HTTP verify writes a redacted verification log row through the store", async () => {
    const session = await bootstrap();
    const res = await apiCall("/api/verify/case-b-reviewer-detail", {
      method: "POST",
      session,
      body: {},
    });
    expect(res.status).toBe(200);
    expect(res.json.status).toBe("PASSED");
    expect(res.text.includes("AML_RULE:")).toBe(false);
    expect(res.text.includes("DO-NOT-LEAK")).toBe(false);
    const db = new Database(dbPath, { readonly: true });
    try {
      const row = db
        .query(
          "SELECT check_id, status, observed_json FROM uat_verification_logs WHERE check_id = 'case-b-reviewer-detail' ORDER BY rowid DESC LIMIT 1",
        )
        .get() as { check_id: string; status: string; observed_json: string } | null;
      expect(row).not.toBeNull();
      expect(row?.status).toBe("PASSED");
      expect(row?.observed_json.includes("AML_RULE:")).toBe(false);
      expect(row?.observed_json.includes("DO-NOT-LEAK")).toBe(false);
    } finally {
      db.close();
    }
  });
});

describe("read-only guards and cross-edge helper", () => {
  test("createReadOnlyClients constructs four read-only clients and every write helper rejects before HTTP", async () => {
    const clients = createReadOnlyClients({ readOnly: true });
    expect(Object.keys(clients).sort()).toEqual(["caseBOwner", "datalab", "operator", "verifier"]);
    for (const client of Object.values(clients)) {
      expect(client instanceof ProductClient).toBe(true);
      expect(client.readOnly).toBe(true);
    }
    const before = stubState.requests.length;
    const checks = [
      { client: clients.verifier, method: "adminPost" },
      { client: clients.verifier, method: "merchantPost" },
      { client: clients.verifier, method: "checkoutPost" },
      { client: clients.verifier, method: "operatorPost" },
    ] as const;
    for (const entry of checks) {
      const response =
        entry.method === "adminPost" || entry.method === "operatorPost"
          ? await entry.client[entry.method]("/x", {})
          : await entry.client[entry.method]("/x", {});
      expect(response.ok).toBe(false);
      expect(response.code).toBe("READ_ONLY_VIOLATION");
    }
    for (const client of Object.values(clients)) {
      const admin = await client.adminPost("/x", {});
      const merchant = await client.merchantPost("/x", {});
      const checkout = await client.checkoutPost("/x", {});
      const operator = await client.operatorPost("/x", {});
      for (const response of [admin, merchant, checkout, operator]) {
        expect(response.ok).toBe(false);
        expect(response.code).toBe("READ_ONLY_VIOLATION");
      }
    }
    const direct = new ProductClient({ readOnly: true, identity: "verifier" });
    const directResponse = await direct.adminPost("/x", {});
    expect(directResponse.ok).toBe(false);
    expect(directResponse.code).toBe("READ_ONLY_VIOLATION");
    expect(stubState.requests.length).toBe(before);
  });

  test("edgeGet sends the client identity token across edges and rejects unsafe paths", async () => {
    const clients = createReadOnlyClients({ readOnly: true });
    const admin = await clients.caseBOwner.edgeGet("admin", `/api/v1/admin/aml/cases/${CANONICAL_CASE_ID}`);
    expect(admin.ok).toBe(false);
    expect(admin.status).toBe(401);
    expect(admin.code).toBe("AUTH_INVALID");
    const merchant = await clients.caseBOwner.edgeGet("merchant", `/api/v1/admin/aml/cases/${CANONICAL_CASE_ID}`);
    expect(merchant.ok).toBe(false);
    expect(merchant.status).toBe(404);
    expect(merchant.code).toBe("NOT_FOUND");
    const adminCall = [...stubState.requests]
      .reverse()
      .find((entry) => entry.plane === "admin" && entry.path.startsWith("/api/v1/admin/aml/cases/"));
    expect(adminCall?.tokenEmail).toBe(EMAILS.caseBOwner);
    expect(adminCall?.tokenChannel).toBe("merchant");

    const before = stubState.requests.length;
    for (const badPath of [
      "/internal/admin/aml/cases/x",
      "/api/v1/admin/../admin/aml/cases/x",
      "/api/v1/admin/aml/cases/%2e%2e/secret",
      "http://evil.example/api/v1/admin/aml/cases/x",
    ]) {
      const response = await clients.verifier.edgeGet("admin", badPath);
      expect(response.ok).toBe(false);
      expect(response.code).toBe("INVALID_PATH");
    }
    expect(stubState.requests.length).toBe(before);
  });
});

describe("honest FAILED cases and stub shape guards", () => {
  test("case-a-healthy-scenario passes on healthy stub and fails on timeout stub", async () => {
    stubState.config.scenarioMode = "healthy";
    const healthy = await runVerifier("case-a-healthy-scenario", {}, ctxWithLink());
    assertResultShape(healthy, "case-a-healthy-scenario", "PASSED");
    expect(healthy.observed.join(" ")).toContain("overallFailureChancePercent=0");
    expect(healthy.observed.join(" ")).toContain("SUBMIT weight 40");
    expect(healthy.observed.join(" ")).toContain("timeout-hang weight 14");

    stubState.config.scenarioMode = "timeout";
    const timeout = await runVerifier("case-a-healthy-scenario", {}, ctxWithLink());
    assertResultShape(timeout, "case-a-healthy-scenario", "FAILED");
    expect(timeout.reason).toBe(
      "The Sandbox Edfali scenario is not the Healthy baseline (failure 0%, SUBMIT weight 40, timeout-hang weight 14).",
    );
  });

  test("area-a12 rejects a duplicate hiding a missing provider even at 20 rows", async () => {
    const id = "area-a12-fake-rails";
    assertResultShape(await runVerifier(id, {}, ctxWithLink()), id, "PASSED");
    stubState.config.duplicateProvider = true;
    assertResultShape(await runVerifier(id, {}, ctxWithLink()), id, "FAILED");
  });

  test("area-a03 requires the summary wrapper and kybStatus", async () => {
    const good = await runVerifier("area-a03-merchants", {}, ctxWithLink());
    assertResultShape(good, "area-a03-merchants", "PASSED");

    stubState.config.merchantsBareSummary = true;
    const bare = await runVerifier("area-a03-merchants", {}, ctxWithLink());
    assertResultShape(bare, "area-a03-merchants", "FAILED");
    stubState.config.merchantsBareSummary = false;

    stubState.config.merchantsMissingKyb = true;
    const missingKyb = await runVerifier("area-a03-merchants", {}, ctxWithLink());
    assertResultShape(missingKyb, "area-a03-merchants", "FAILED");
    stubState.config.merchantsMissingKyb = false;
  });

  test("area-a08 requires byDomain as an array of {domain,count}", async () => {
    const good = await runVerifier("area-a08-approvals", {}, ctxWithLink());
    assertResultShape(good, "area-a08-approvals", "PASSED");
    stubState.config.approvalsByDomainObject = true;
    const bad = await runVerifier("area-a08-approvals", {}, ctxWithLink());
    assertResultShape(bad, "area-a08-approvals", "FAILED");
    expect(bad.reason).toBe(
      "Approvals summary did not answer HTTP 200 with totalPending greater than 0, byState object and byDomain array of {domain,count}.",
    );
    stubState.config.approvalsByDomainObject = false;
  });

  test("a13-backup-overview fails when WAL fields are missing instead of defaulting to zero", async () => {
    const good = await runVerifier("a13-backup-overview", {}, ctxWithLink());
    assertResultShape(good, "a13-backup-overview", "PASSED");
    stubState.config.backupsOmitWal = true;
    const bad = await runVerifier("a13-backup-overview", {}, ctxWithLink());
    assertResultShape(bad, "a13-backup-overview", "FAILED");
    expect(bad.observed.join(" ")).toContain("wal missing");
    expect(bad.observed.join(" ")).not.toContain("wal.archiveLagSeconds=0");
    stubState.config.backupsOmitWal = false;
  });

  test("case-a-initiate fails when attempt detail status is blank", async () => {
    const good = await runVerifier("case-a-initiate", SHAPE_PARAMS["case-a-initiate"] ?? {}, ctxWithLink());
    assertResultShape(good, "case-a-initiate", "PASSED");
    stubState.config.blankAttemptStatus = true;
    const bad = await runVerifier("case-a-initiate", SHAPE_PARAMS["case-a-initiate"] ?? {}, ctxWithLink());
    assertResultShape(bad, "case-a-initiate", "FAILED");
    expect(bad.observed.join(" ")).toContain("attempt.status=missing");
    stubState.config.blankAttemptStatus = false;
  });

  test("case-a-replay fails on successCount 0 or an unfiltered linkId list", async () => {
    const good = await runVerifier("case-a-replay", SHAPE_PARAMS["case-a-replay"] ?? {}, ctxWithLink());
    assertResultShape(good, "case-a-replay", "PASSED");

    stubState.config.replaySuccessCountZero = true;
    const zeroGroup = await runVerifier("case-a-replay", SHAPE_PARAMS["case-a-replay"] ?? {}, ctxWithLink());
    assertResultShape(zeroGroup, "case-a-replay", "FAILED");
    expect(zeroGroup.reason).toBe(
      "Replay produced a different attempt id, more than one attempt group success, more than one journal entry or more than one Fake Rails transaction.",
    );
    stubState.config.replaySuccessCountZero = false;

    stubState.config.unfilteredLinkList = true;
    const unfiltered = await runVerifier("case-a-replay", SHAPE_PARAMS["case-a-replay"] ?? {}, ctxWithLink());
    assertResultShape(unfiltered, "case-a-replay", "FAILED");
    expect(unfiltered.observed.join(" ")).toContain("oneAttempt=false");
    stubState.config.unfilteredLinkList = false;
  });

  test("datalab-case-a-ready is BLOCKED without a prepared link key", async () => {
    const result = await runVerifier("datalab-case-a-ready", {}, ctxWithLink(null));
    assertResultShape(result, "datalab-case-a-ready", "BLOCKED");
    expect(result.reason).toBe("No prepared link from prepare-case-a exists in this session.");
    expect(result.fixHint).toBe(
      "Run Data Lab prepare-case-a first or press Check now on Case A with a fresh sbx_ link.",
    );
  });
});
