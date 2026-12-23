import { VERIFIER_SPECS } from "../../catalog/l5/verifiers.ts";
import type { VerificationResult } from "../../catalog/l5/types.ts";
import { labMerchantId, publicCheckoutUrl } from "../credentials.ts";
import { HttpError } from "../http.ts";
import {
  createReadOnlyClients,
  ProductClient,
  type ProductResponse,
  type VerifierClients,
} from "../product-client.ts";
import { redactString } from "../redact.ts";
import { UatStore } from "../store.ts";
import { getAction } from "./catalog.ts";
import {
  CANONICAL_CASE_ID,
  CANONICAL_CASE_MERCHANT_EMAIL,
  getPreflightCacheState,
  lookupCanonicalCase,
  operatorAuthoritiesValid,
  type EvidenceRow,
} from "./preflight.ts";

export interface ActionError {
  step: string;
  code: string;
  message: string;
}

export interface RunResult {
  actionId: string;
  ok: boolean;
  result?: Record<string, unknown>;
  didForYou: string[];
  error?: ActionError;
  verification: VerificationResult;
  logId: string;
}

type VerificationCheckId =
  | "case-a-ready"
  | "case-a-healthy-scenario"
  | "datalab-case-b-ready";

interface VerificationCopy {
  expected: string[];
  failedReason: string;
  failedFixHint: string;
}

const VERIFICATION_FALLBACKS: Record<VerificationCheckId, VerificationCopy> = {
  "case-a-ready": {
    expected: [
      "The pay summary says SANDBOX, test mode, 125.0000 LYD, and offers Edfali.",
      "The Sandbox scenario for Edfali is timeout_on_confirm: failure 100%, SUBMIT 100%, Timeout hang above step TTL 100.",
    ],
    failedReason:
      "Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link.",
    failedFixHint:
      "Read the red observed items, fix preparation (R1–R3 or Data Lab prepare-case-a), then press Check now again.",
  },
  "case-a-healthy-scenario": {
    expected: [
      "The Sandbox Edfali scenario has failure 0%, latency 20–120 ms, default SUBMIT weight 40 and timeout-hang weight 14; the bank can answer again.",
    ],
    failedReason:
      "The Sandbox Edfali scenario is not the Healthy baseline (failure 0%, SUBMIT weight 40, timeout-hang weight 14).",
    failedFixHint:
      "Apply Healthy baseline on Edfali on the Sandbox plane (Recipe R4) and press Check now again.",
  },
  "datalab-case-b-ready": {
    expected: [
      "The seeded confidential case AML-00021565 is readable and the non-AML OPERATOR and owning-merchant accounts exist.",
    ],
    failedReason:
      "The confidential case, non-AML OPERATOR account or owning-merchant fixture is missing or wrong.",
    failedFixHint: "Run core-rs admin seed-uat and ensure the Live synthetic seed ran.",
  },
};

const RESET_CHECKLIST = [
  "MERCHANT_SCOPE_VERIFIED",
  "LIVE_ISOLATION_CONFIRMED",
  "RESET_IMPACT_ACKNOWLEDGED",
  "AUTHORITY_CONFIRMED",
];

const PREPARE_DID_FOR_YOU = [
  "Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.",
  "Applied timeout_on_confirm to edfali on the Sandbox plane.",
  "Returned the link key and rail so the shared ready check can prove both facts.",
];

const RESET_DID_FOR_YOU = [
  "Reset the fixed Sandbox lab merchant workspace.",
  "Restored Edfali to Healthy baseline on the Sandbox plane.",
];

const FIND_CASE_B_DID_FOR_YOU = [
  "Found one seeded confidential open AML case and returned only its non-confidential identifiers.",
  "Confirmed the owning merchant account and the non-AML OPERATOR account exist.",
  "Pre-filled the reviewer, operator and merchant comparisons for the shared ready check.",
];

const preparedLinkKeys = new Map<string, string>();
const boundStores = new Map<string, UatStore>();
let fallbackStore: UatStore | null = null;

export function bindDatalabStore(sessionId: string, store: UatStore): void {
  boundStores.set(sessionId, store);
}

export function getLastPreparedLinkKey(sessionId: string): string | null {
  return preparedLinkKeys.get(sessionId) ?? null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function numberValue(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function verificationCopy(checkId: VerificationCheckId): VerificationCopy {
  const spec = VERIFIER_SPECS[checkId];
  const fallback = VERIFICATION_FALLBACKS[checkId];
  if (spec) {
    return {
      expected:
        Array.isArray(spec.expected) && spec.expected.length > 0
          ? spec.expected
          : fallback.expected,
      failedReason: spec.failedReason || fallback.failedReason,
      failedFixHint: spec.failedFixHint || fallback.failedFixHint,
    };
  }
  return fallback;
}

function httpStatusOf(response: ProductResponse): number | null {
  return response.status > 0 ? response.status : null;
}

function redactedSummary(parts: string[]): string {
  return redactString(parts.join(" "));
}

function evidenceRow(
  label: string,
  target: string,
  response: ProductResponse,
  summary: string,
): EvidenceRow {
  return {
    label,
    target,
    httpStatus: httpStatusOf(response),
    summary: redactString(summary),
  };
}

function findEdfaliScenario(body: unknown): Record<string, unknown> | null {
  if (!isRecord(body) || !Array.isArray(body.scenarios)) return null;
  for (const entry of body.scenarios) {
    if (isRecord(entry) && entry.railCode === "edfali") return entry;
  }
  return null;
}

function finalizeVerification(
  checkId: VerificationCheckId,
  ok: boolean,
  observed: string[],
  evidence: EvidenceRow[],
): VerificationResult {
  const copy = verificationCopy(checkId);
  const safeObserved = (observed.length > 0 ? observed : ["No observation recorded."]).map(
    (line) => redactString(line),
  );
  const safeEvidence =
    evidence.length > 0
      ? evidence.map((row) => ({ ...row, summary: redactString(row.summary) }))
      : [
          {
            label: "Data Lab verifier",
            target:
              checkId === "case-a-ready"
                ? "/api/v1/pay/"
                : checkId === "case-a-healthy-scenario"
                  ? "/api/v1/admin/sandbox/fake-rails/scenarios"
                  : "/api/v1/admin/aml/cases",
            httpStatus: null,
            summary: safeObserved[0],
          },
        ];
  return {
    checkId,
    status: ok ? "PASSED" : "FAILED",
    observed: safeObserved,
    expected: [...copy.expected],
    reason: ok ? null : copy.failedReason,
    fixHint: ok ? null : copy.failedFixHint,
    checkedAt: new Date().toISOString(),
    evidence: safeEvidence,
  };
}

function failureVerification(
  checkId: VerificationCheckId,
  observedLine: string,
  target: string,
  httpStatus: number | null,
  evidence?: EvidenceRow[],
): VerificationResult {
  const line = redactString(observedLine);
  const rows =
    evidence && evidence.length > 0
      ? evidence
      : [
          {
            label: "Data Lab action step",
            target: target || "/api/v1/admin/sandbox/overview",
            httpStatus,
            summary: line,
          },
        ];
  return finalizeVerification(checkId, false, [line], rows);
}

async function verifyCaseAReady(
  clients: VerifierClients,
  linkKey: string | null,
): Promise<VerificationResult> {
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  if (typeof linkKey !== "string" || linkKey.length === 0) {
    return failureVerification(
      "case-a-ready",
      "No prepared link key in this session; paste your sbx_ link key or run Data Lab prepare-case-a.",
      "/api/v1/pay/",
      null,
    );
  }

  let ok = true;
  const payPath = `/pay/${encodeURIComponent(linkKey)}`;
  const pay = await clients.verifier.checkoutGet(payPath);
  evidence.push(
    evidenceRow(
      `GET /api/v1${payPath}`,
      `/api/v1${payPath}`,
      pay,
      pay.ok ? `HTTP ${pay.status}; pay summary read` : `HTTP ${pay.status} ${pay.code ?? ""}`,
    ),
  );
  if (!pay.ok || pay.status !== 200 || !isRecord(pay.body)) {
    ok = false;
    observed.push(`pay summary HTTP ${pay.status} ${pay.code ?? ""}`.trim());
  } else {
    const body = pay.body;
    const rails = Array.isArray(body.visibleRails) ? body.visibleRails : [];
    const railCodes = rails
      .map((entry) => (isRecord(entry) && typeof entry.code === "string" ? entry.code : ""))
      .filter((code) => code.length > 0);
    const hasEdfali = railCodes.includes("edfali");
    observed.push(
      `env=${String(body.env)}`,
      `executionPlane=${String(body.executionPlane)}`,
      `testMode=${String(body.testMode)}`,
      `amount=${String(body.amount)} ${String(body.currency)}`,
      `status=${String(body.status)}`,
      hasEdfali ? "visible rail edfali" : `visible rails=${railCodes.join(",") || "none"}`,
    );
    if (
      body.env !== "SANDBOX" ||
      body.executionPlane !== "SANDBOX" ||
      body.testMode !== true ||
      body.amount !== "125.0000" ||
      body.currency !== "LYD" ||
      body.status !== "PENDING" ||
      !hasEdfali
    ) {
      ok = false;
    }
  }

  const overview = await clients.verifier.adminGet("/sandbox/overview");
  evidence.push(
    evidenceRow(
      "GET /api/v1/admin/sandbox/overview",
      "/api/v1/admin/sandbox/overview",
      overview,
      overview.ok
        ? `HTTP ${overview.status}; plane=${isRecord(overview.body) ? String(overview.body.plane) : "unknown"}`
        : `HTTP ${overview.status} ${overview.code ?? ""}`,
    ),
  );
  const overviewBody =
    overview.ok && overview.status === 200 && isRecord(overview.body) ? overview.body : null;
  if (overviewBody === null || overviewBody.plane !== "SANDBOX") {
    ok = false;
    observed.push(
      overviewBody === null
        ? `overview HTTP ${overview.status}`
        : `overview plane=${String(overviewBody.plane)}`,
    );
  } else {
    const fakeRailsOk =
      isRecord(overviewBody.fakeRails) && overviewBody.fakeRails.ok === true;
    observed.push(`overview plane=${String(overviewBody.plane)}`, `fakeRails.ok=${String(fakeRailsOk)}`);
  }

  const scenarios = await clients.verifier.adminGet("/sandbox/fake-rails/scenarios");
  evidence.push(
    evidenceRow(
      "GET /api/v1/admin/sandbox/fake-rails/scenarios",
      "/api/v1/admin/sandbox/fake-rails/scenarios",
      scenarios,
      scenarios.ok ? `HTTP ${scenarios.status}; scenarios read` : `HTTP ${scenarios.status} ${scenarios.code ?? ""}`,
    ),
  );
  const edfali =
    scenarios.ok && scenarios.status === 200 ? findEdfaliScenario(scenarios.body) : null;
  if (edfali === null) {
    ok = false;
    observed.push("Edfali scenario missing from Sandbox scenarios.");
  } else {
    const enabled = edfali.enabled === true;
    const failure = numberValue(edfali.overallFailureChancePercent);
    const submit = isRecord(edfali.phaseBreakdown)
      ? numberValue(edfali.phaseBreakdown.submitFailWeight)
      : null;
    const timeout = isRecord(edfali.failureModeWeights)
      ? numberValue(edfali.failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL)
      : null;
    observed.push(
      `enabled=${String(enabled)}`,
      `overallFailureChancePercent=${String(failure)}`,
      `SUBMIT weight ${String(submit)}`,
      `timeout-hang weight ${String(timeout)}`,
    );
    if (!(enabled && failure === 100 && submit === 100 && timeout === 100)) ok = false;
  }

  return finalizeVerification("case-a-ready", ok, observed, evidence);
}

async function verifyCaseAHealthyScenario(
  clients: VerifierClients,
): Promise<VerificationResult> {
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const scenarios = await clients.verifier.adminGet("/sandbox/fake-rails/scenarios");
  evidence.push(
    evidenceRow(
      "GET /api/v1/admin/sandbox/fake-rails/scenarios",
      "/api/v1/admin/sandbox/fake-rails/scenarios",
      scenarios,
      scenarios.ok ? `HTTP ${scenarios.status}; scenarios read` : `HTTP ${scenarios.status} ${scenarios.code ?? ""}`,
    ),
  );
  let ok = true;
  const edfali =
    scenarios.ok && scenarios.status === 200 ? findEdfaliScenario(scenarios.body) : null;
  if (edfali === null) {
    ok = false;
    observed.push(
      scenarios.ok && scenarios.status === 200
        ? "Edfali scenario missing from Sandbox scenarios."
        : `Edfali scenarios HTTP ${scenarios.status} ${scenarios.code ?? ""}`.trim(),
    );
  } else {
    const enabled = edfali.enabled === true;
    const failure = numberValue(edfali.overallFailureChancePercent);
    const submit = isRecord(edfali.phaseBreakdown)
      ? numberValue(edfali.phaseBreakdown.submitFailWeight)
      : null;
    const timeout = isRecord(edfali.failureModeWeights)
      ? numberValue(edfali.failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL)
      : null;
    const latency = isRecord(edfali.latencyMs) ? edfali.latencyMs : null;
    const minLatency = latency ? numberValue(latency.min) : null;
    const maxLatency = latency ? numberValue(latency.max) : null;
    observed.push(
      `enabled=${String(enabled)}`,
      `overallFailureChancePercent=${String(failure)}`,
      `SUBMIT weight ${String(submit)}`,
      `timeout-hang weight ${String(timeout)}`,
      `latencyMs=${String(minLatency)}–${String(maxLatency)}`,
    );
    if (
      !(
        enabled &&
        failure === 0 &&
        submit === 40 &&
        timeout === 14 &&
        minLatency === 20 &&
        maxLatency === 120
      )
    ) {
      ok = false;
    }
  }
  return finalizeVerification("case-a-healthy-scenario", ok, observed, evidence);
}

async function verifyDatalabCaseBReady(
  clients: VerifierClients,
): Promise<VerificationResult> {
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  let ok = true;

  const lookup = await lookupCanonicalCase(clients.verifier, true);
  evidence.push(...lookup.evidence);
  if (lookup.status === "found") {
    observed.push("canonical confidential case AML-00021565 found");
  } else if (lookup.status === "absent") {
    ok = false;
    observed.push("canonical confidential case AML-00021565 not found");
  } else {
    ok = false;
    observed.push(
      `AML case lookup HTTP ${lookup.response.status} ${lookup.response.code ?? ""}`.trim(),
    );
  }

  const me = await clients.operator.operatorGet("/auth/me");
  evidence.push(
    evidenceRow(
      "GET /api/v1/admin/auth/me",
      "/api/v1/admin/auth/me",
      me,
      me.ok ? `HTTP ${me.status}; operator session read` : `HTTP ${me.status} ${me.code ?? ""}`,
    ),
  );
  if (!me.ok || me.status !== 200 || !isRecord(me.body) || !isRecord(me.body.principal)) {
    ok = false;
    observed.push(`operator auth/me HTTP ${me.status} ${me.code ?? ""}`.trim());
  } else {
    const principal = me.body.principal;
    const roleOk = principal.role === "OPERATOR";
    const authoritiesOk = operatorAuthoritiesValid(principal.authorities);
    observed.push(`operator role=${String(principal.role)}`);
    observed.push(
      authoritiesOk
        ? "operator authorities count=8 with no aml authority"
        : "operator authority set does not match the 8-key non-AML set",
    );
    if (!roleOk || !authoritiesOk) ok = false;
  }

  const payments = await clients.caseBOwner.merchantGet("/payments?page=1&pageSize=1");
  evidence.push(
    evidenceRow(
      "GET /api/v1/merchant/payments",
      "/api/v1/merchant/payments?page=1&pageSize=1",
      payments,
      payments.ok ? `HTTP ${payments.status}; merchant payments read` : `HTTP ${payments.status} ${payments.code ?? ""}`,
    ),
  );
  if (!payments.ok || payments.status !== 200 || !isRecord(payments.body)) {
    ok = false;
    observed.push(`merchant payments HTTP ${payments.status} ${payments.code ?? ""}`.trim());
  } else {
    const list = Array.isArray(payments.body.payments) ? payments.body.payments : [];
    const first = list.length > 0 && isRecord(list[0]) ? list[0] : null;
    const bound = first !== null && first.merchantId === "10be6c18-d37b-747e-8889-0000000000e2";
    observed.push(
      bound
        ? "merchant owner bound to the canonical Case B merchant"
        : "merchant owner is not bound to the canonical Case B merchant",
    );
    if (!bound) ok = false;
  }

  return finalizeVerification("datalab-case-b-ready", ok, observed, evidence);
}

function recordActionLog(
  store: UatStore,
  sessionId: string,
  actionId: string,
  ok: boolean,
  resultPayload: unknown,
  summary: string,
  startedAt: number,
): string {
  return store.recordAction({
    sessionId,
    actionId,
    ok,
    result: resultPayload,
    summary: redactString(summary),
    durationMs: Math.max(0, Math.round(performance.now() - startedAt)),
    createdAt: new Date().toISOString(),
  });
}

function storeFor(sessionId: string, override?: UatStore): UatStore {
  const bound = override ?? boundStores.get(sessionId);
  if (bound) return bound;
  if (fallbackStore === null) fallbackStore = new UatStore(":memory:");
  return fallbackStore;
}

function isOkHttp(response: ProductResponse, expectedStatus: number): boolean {
  if (!response.ok || response.status !== expectedStatus) return false;
  if (isRecord(response.body) && response.body.ok === false) return false;
  return true;
}

function extractSeedLinkKey(body: unknown): string {
  if (!isRecord(body)) return "";
  const keys = Array.isArray(body.linkKeys) ? body.linkKeys : [];
  const candidate = keys.length > 0 ? keys[0] : body.linkKey;
  return typeof candidate === "string" ? candidate : "";
}

function resetCountsFromBody(body: unknown): {
  links: number;
  applications: number;
  attempts: number;
  disputes: number;
} | null {
  if (!isRecord(body)) return null;
  const links = numberValue(body.links);
  const applications = numberValue(body.applications);
  const attempts = numberValue(body.attempts);
  const disputes = numberValue(body.disputes);
  if (links === null || applications === null || attempts === null || disputes === null) {
    return null;
  }
  return { links, applications, attempts, disputes };
}

async function executePrepareCaseA(
  sessionId: string,
  store: UatStore,
  startedAt: number,
): Promise<RunResult> {
  const actionId = "prepare-case-a";
  const merchantId = labMerchantId();
  const datalab = new ProductClient({ identity: "datalab" });

  const fail = (
    step: string,
    code: string,
    message: string,
    target: string,
    httpStatus: number | null,
  ): RunResult => {
    const verification = failureVerification(
      "case-a-ready",
      `${step}: ${message}`,
      target,
      httpStatus,
    );
    const error: ActionError = {
      step,
      code: redactString(code),
      message: redactString(message),
    };
    const logId = recordActionLog(
      store,
      sessionId,
      actionId,
      false,
      error,
      `${actionId} failed at ${step}: ${error.code}`,
      startedAt,
    );
    return { actionId, ok: false, error, didForYou: [], verification, logId };
  };

  const resetBody = {
    merchantId,
    confirm: "RESET",
    checklist: [...RESET_CHECKLIST],
  };
  const reset = await datalab.adminPost("/sandbox/reset", resetBody);
  if (!isOkHttp(reset, 200)) {
    return fail(
      "reset",
      reset.code ?? `HTTP_${reset.status}`,
      reset.message || `Reset failed at HTTP ${reset.status}.`,
      "/api/v1/admin/sandbox/reset",
      httpStatusOf(reset),
    );
  }

  const seedPath = `/sandbox/merchants/${encodeURIComponent(merchantId)}/seed`;
  const seed = await datalab.adminPost(seedPath, {});
  if (!isOkHttp(seed, 201)) {
    return fail(
      "seed",
      seed.code ?? `HTTP_${seed.status}`,
      seed.message || `Seed failed at HTTP ${seed.status}.`,
      `/api/v1/admin${seedPath}`,
      httpStatusOf(seed),
    );
  }
  const linkKey = extractSeedLinkKey(seed.body);
  seed.body = null;
  if (!linkKey.startsWith("sbx_")) {
    return fail(
      "seed",
      "INVALID_SEED_RESPONSE",
      "Seed response did not include a fresh sbx_ link key.",
      `/api/v1/admin${seedPath}`,
      httpStatusOf(seed),
    );
  }

  const presetPath = "/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm";
  const preset = await datalab.adminPost(presetPath, {});
  if (!isOkHttp(preset, 200)) {
    return fail(
      "preset",
      preset.code ?? `HTTP_${preset.status}`,
      preset.message || `Preset failed at HTTP ${preset.status}.`,
      `/api/v1/admin${presetPath}`,
      httpStatusOf(preset),
    );
  }

  const payPath = `/pay/${encodeURIComponent(linkKey)}`;
  const pay = await datalab.checkoutGet(payPath);
  if (!isOkHttp(pay, 200) || !isRecord(pay.body)) {
    return fail(
      "readiness",
      pay.code ?? `HTTP_${pay.status}`,
      pay.ok ? "Pay summary response was not a JSON object." : pay.message || `Pay summary failed at HTTP ${pay.status}.`,
      `/api/v1${payPath}`,
      httpStatusOf(pay),
    );
  }
  const payBody = pay.body;
  const visibleRails = Array.isArray(payBody.visibleRails) ? payBody.visibleRails : [];
  const hasEdfali = visibleRails.some(
    (entry) => isRecord(entry) && entry.code === "edfali",
  );
  if (
    payBody.env !== "SANDBOX" ||
    payBody.status !== "PENDING" ||
    payBody.amount !== "125.0000" ||
    payBody.currency !== "LYD" ||
    payBody.testMode !== true ||
    !hasEdfali
  ) {
    return fail(
      "readiness",
      "READINESS_FAILED",
      "The fresh Sandbox pay summary is not PENDING 125.0000 LYD in test mode with Edfali.",
      `/api/v1${payPath}`,
      200,
    );
  }

  const scenarios = await datalab.adminGet("/sandbox/fake-rails/scenarios");
  if (!isOkHttp(scenarios, 200)) {
    return fail(
      "readiness",
      scenarios.code ?? `HTTP_${scenarios.status}`,
      scenarios.message || `Scenarios request failed at HTTP ${scenarios.status}.`,
      "/api/v1/admin/sandbox/fake-rails/scenarios",
      httpStatusOf(scenarios),
    );
  }
  const edfali = findEdfaliScenario(scenarios.body);
  const failureValue = edfali ? numberValue(edfali.overallFailureChancePercent) : null;
  const submitValue =
    edfali && isRecord(edfali.phaseBreakdown)
      ? numberValue(edfali.phaseBreakdown.submitFailWeight)
      : null;
  const timeoutValue =
    edfali && isRecord(edfali.failureModeWeights)
      ? numberValue(edfali.failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL)
      : null;
  if (
    edfali === null ||
    failureValue === null ||
    submitValue === null ||
    timeoutValue === null ||
    failureValue !== 100 ||
    submitValue !== 100 ||
    timeoutValue !== 100
  ) {
    return fail(
      "readiness",
      "READINESS_FAILED",
      "The Edfali timeout_on_confirm scenario was not applied on the Sandbox plane.",
      "/api/v1/admin/sandbox/fake-rails/scenarios",
      httpStatusOf(scenarios),
    );
  }

  const overviewPath = `/sandbox/merchants/${encodeURIComponent(merchantId)}/overview`;
  const overview = await datalab.adminGet(overviewPath);
  if (!isOkHttp(overview, 200)) {
    return fail(
      "readiness",
      overview.code ?? `HTTP_${overview.status}`,
      overview.message || `Merchant overview failed at HTTP ${overview.status}.`,
      `/api/v1/admin${overviewPath}`,
      httpStatusOf(overview),
    );
  }
  const counts =
    isRecord(overview.body) && isRecord(overview.body.counts) ? overview.body.counts : null;
  const wallets = counts ? numberValue(counts.wallets) : null;
  const applications = counts ? numberValue(counts.applications) : null;
  const links = counts ? numberValue(counts.links) : null;
  const attempts = counts ? numberValue(counts.attempts) : null;
  if (
    counts === null ||
    wallets === null ||
    applications === null ||
    links === null ||
    attempts === null ||
    wallets !== 1 ||
    applications !== 1 ||
    links !== 3 ||
    attempts !== 0
  ) {
    return fail(
      "readiness",
      "READINESS_FAILED",
      "The Sandbox workspace counts are not 1 wallet, 1 application, 3 links and 0 payments.",
      `/api/v1/admin${overviewPath}`,
      httpStatusOf(overview),
    );
  }

  const verification = await verifyCaseAReady(
    createReadOnlyClients({ readOnly: true }),
    linkKey,
  );
  preparedLinkKeys.set(sessionId, linkKey);

  const result: Record<string, unknown> = {
    linkKey,
    checkoutUrl: `${publicCheckoutUrl()}/pay/${linkKey}`,
    amount: "125.0000",
    currency: "LYD",
    rail: "edfali",
    merchantId,
    workspace: { wallets, applications, links, payments: attempts },
    scenario: {
      preset: "timeout_on_confirm",
      overallFailureChancePercent: failureValue,
      submitFailWeight: submitValue,
      timeoutHangWeight: timeoutValue,
    },
    ready: verification.status === "PASSED",
    verification,
  };
  const didForYou = [...PREPARE_DID_FOR_YOU];
  const logId = recordActionLog(
    store,
    sessionId,
    actionId,
    true,
    result,
    `prepared Sandbox link ${linkKey} for edfali timeout_on_confirm`,
    startedAt,
  );
  return { actionId, ok: true, result, didForYou, verification, logId };
}

async function executeResetCaseA(
  sessionId: string,
  store: UatStore,
  startedAt: number,
): Promise<RunResult> {
  const actionId = "reset-case-a";
  const merchantId = labMerchantId();
  const datalab = new ProductClient({ identity: "datalab" });

  const fail = (
    step: string,
    code: string,
    message: string,
    target: string,
    httpStatus: number | null,
  ): RunResult => {
    const verification = failureVerification(
      "case-a-healthy-scenario",
      `${step}: ${message}`,
      target,
      httpStatus,
    );
    const error: ActionError = {
      step,
      code: redactString(code),
      message: redactString(message),
    };
    const logId = recordActionLog(
      store,
      sessionId,
      actionId,
      false,
      error,
      `${actionId} failed at ${step}: ${error.code}`,
      startedAt,
    );
    return { actionId, ok: false, error, didForYou: [], verification, logId };
  };

  const reset = await datalab.adminPost("/sandbox/reset", {
    merchantId,
    confirm: "RESET",
    checklist: [...RESET_CHECKLIST],
  });
  if (!isOkHttp(reset, 200)) {
    return fail(
      "reset",
      reset.code ?? `HTTP_${reset.status}`,
      reset.message || `Reset failed at HTTP ${reset.status}.`,
      "/api/v1/admin/sandbox/reset",
      httpStatusOf(reset),
    );
  }
  preparedLinkKeys.delete(sessionId);
  const counts = resetCountsFromBody(reset.body);
  if (counts === null) {
    return fail(
      "reset",
      "INVALID_RESET_RESPONSE",
      "Reset response omitted the workspace counts.",
      "/api/v1/admin/sandbox/reset",
      httpStatusOf(reset),
    );
  }

  const presetPath = "/sandbox/fake-rails/scenarios/preset/edfali/healthy";
  const preset = await datalab.adminPost(presetPath, {});
  if (!isOkHttp(preset, 200)) {
    return fail(
      "preset",
      preset.code ?? `HTTP_${preset.status}`,
      preset.message || `Preset failed at HTTP ${preset.status}.`,
      `/api/v1/admin${presetPath}`,
      httpStatusOf(preset),
    );
  }
  const scenarios = await datalab.adminGet("/sandbox/fake-rails/scenarios");
  if (!isOkHttp(scenarios, 200)) {
    return fail(
      "preset",
      scenarios.code ?? `HTTP_${scenarios.status}`,
      scenarios.message || `Scenarios request failed at HTTP ${scenarios.status}.`,
      "/api/v1/admin/sandbox/fake-rails/scenarios",
      httpStatusOf(scenarios),
    );
  }
  const edfali = findEdfaliScenario(scenarios.body);
  const enabled = edfali !== null && edfali.enabled === true;
  const failureValue = edfali ? numberValue(edfali.overallFailureChancePercent) : null;
  const submitValue =
    edfali && isRecord(edfali.phaseBreakdown)
      ? numberValue(edfali.phaseBreakdown.submitFailWeight)
      : null;
  const timeoutValue =
    edfali && isRecord(edfali.failureModeWeights)
      ? numberValue(edfali.failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL)
      : null;
  if (
    edfali === null ||
    !enabled ||
    failureValue === null ||
    submitValue === null ||
    timeoutValue === null ||
    failureValue !== 0 ||
    submitValue !== 40 ||
    timeoutValue !== 14
  ) {
    return fail(
      "preset",
      "PRESET_NOT_APPLIED",
      "The Edfali Healthy baseline scenario was not applied on the Sandbox plane.",
      "/api/v1/admin/sandbox/fake-rails/scenarios",
      httpStatusOf(scenarios),
    );
  }

  const verification = await verifyCaseAHealthyScenario(
    createReadOnlyClients({ readOnly: true }),
  );
  const result: Record<string, unknown> = {
    reset: {
      links: counts.links,
      applications: counts.applications,
      attempts: counts.attempts,
      disputes: counts.disputes,
    },
    scenario: {
      preset: "healthy",
      overallFailureChancePercent: failureValue,
      submitFailWeight: submitValue,
      timeoutHangWeight: timeoutValue,
    },
    ready: verification.status === "PASSED",
    verification,
  };
  const didForYou = [...RESET_DID_FOR_YOU];
  const logId = recordActionLog(
    store,
    sessionId,
    actionId,
    true,
    result,
    "reset Sandbox lab workspace and restored Edfali healthy baseline",
    startedAt,
  );
  return { actionId, ok: true, result, didForYou, verification, logId };
}

async function executeFindCaseB(
  sessionId: string,
  store: UatStore,
  startedAt: number,
): Promise<RunResult> {
  const actionId = "find-case-b";
  const clients = createReadOnlyClients({ readOnly: true });
  const lookup = await lookupCanonicalCase(clients.verifier, true);

  const fail = (
    step: string,
    code: string,
    message: string,
    target: string,
    httpStatus: number | null,
    evidence?: EvidenceRow[],
  ): RunResult => {
    const verification = failureVerification(
      "datalab-case-b-ready",
      `${step}: ${message}`,
      target,
      httpStatus,
      evidence,
    );
    const error: ActionError = {
      step,
      code: redactString(code),
      message: redactString(message),
    };
    const logId = recordActionLog(
      store,
      sessionId,
      actionId,
      false,
      error,
      `${actionId} failed at ${step}: ${error.code}`,
      startedAt,
    );
    return { actionId, ok: false, error, didForYou: [], verification, logId };
  };

  if (lookup.status === "upstream") {
    return fail(
      "lookup",
      lookup.response.code ?? `HTTP_${lookup.response.status}`,
      lookup.response.message || `AML case lookup failed at HTTP ${lookup.response.status}.`,
      "/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50",
      httpStatusOf(lookup.response),
      lookup.evidence,
    );
  }
  if (lookup.status === "absent") {
    return fail(
      "lookup",
      "NO_CONFIDENTIAL_CASE",
      "The seed has no confidential open case AML-00021565 on this plane.",
      "/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50",
      200,
      lookup.evidence,
    );
  }

  const verification = await verifyDatalabCaseBReady(clients);
  const result: Record<string, unknown> = {
    caseId: lookup.row.id === CANONICAL_CASE_ID ? lookup.row.id : CANONICAL_CASE_ID,
    caseRef: lookup.row.caseRef,
    subjectReference: lookup.subjectReference,
    merchantEmail: CANONICAL_CASE_MERCHANT_EMAIL,
    confidential: true,
    allowedRole: ["COMPLIANCE", "MLRO"],
    deniedRole: "OPERATOR",
    accounts: {
      operator: "uat.operator@pg.dev",
      merchantOwner: "uat.caseb.owner@uat.local",
    },
    verification,
  };
  const didForYou = [...FIND_CASE_B_DID_FOR_YOU];
  const logId = recordActionLog(
    store,
    sessionId,
    actionId,
    true,
    result,
    "found confidential case AML-00021565 with non-confidential identifiers only",
    startedAt,
  );
  return { actionId, ok: true, result, didForYou, verification, logId };
}

function assertActionAuthorized(
  actionId: string,
  confirmPhrase: unknown,
  sessionId: string,
): ReturnType<typeof getAction> {
  const action = getAction(actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  const cacheState = getPreflightCacheState(sessionId, action.id);
  if (cacheState === "missing") {
    throw new HttpError(400, "PREFLIGHT_REQUIRED", "Run this action's preflight first.");
  }
  if (cacheState === "failed") {
    throw new HttpError(
      409,
      "PREFLIGHT_FAILED",
      "Fix the failed preflight check and run preflight again.",
    );
  }
  if (action.mutates) {
    if (typeof confirmPhrase !== "string" || confirmPhrase !== action.confirmPhrase) {
      throw new HttpError(
        400,
        "CONFIRMATION_REQUIRED",
        "Type the exact confirmation phrase.",
      );
    }
  }
  return action;
}

export async function runAction(
  actionId: string,
  confirmPhrase: unknown,
  sessionId: string,
  store?: UatStore,
): Promise<RunResult> {
  const action = assertActionAuthorized(actionId, confirmPhrase, sessionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  const resolvedStore = storeFor(sessionId, store);
  const startedAt = performance.now();
  if (action.id === "prepare-case-a") {
    return executePrepareCaseA(sessionId, resolvedStore, startedAt);
  }
  if (action.id === "reset-case-a") {
    return executeResetCaseA(sessionId, resolvedStore, startedAt);
  }
  return executeFindCaseB(sessionId, resolvedStore, startedAt);
}
