import type { VerificationResult } from "./types.ts";
import {
  asArray,
  blockedForResponse,
  blockedPlaneMismatch,
  evidenceRow,
  failed,
  httpStatusOf,
  isRecord,
  nonEmptyString,
  numberValue,
  passed,
  shortHttpSummary,
  staticEvidence,
  makeResult,
  type EvidenceRow,
  type VerifierContext,
} from "./support.ts";
import {
  CANONICAL_CASE_MERCHANT_ID,
  lookupCanonicalCase,
  operatorAuthoritiesValid,
} from "../datalab/preflight.ts";

const CASE_B_READY_FORBIDDEN = [
  "triggerreason",
  "reviewernotes",
  "trigger_reason",
  "reviewer_notes",
  "amount",
  "severity",
  "aml_rule:",
];

function sanitizeCaseBReadyText(value: string): string {
  const lower = value.toLowerCase();
  if (CASE_B_READY_FORBIDDEN.some((token) => lower.includes(token))) {
    return "non-confidential identifier check";
  }
  return value;
}

function findEdfaliScenario(body: unknown): Record<string, unknown> | null {
  if (!isRecord(body)) return null;
  for (const entry of asArray(body.scenarios)) {
    if (isRecord(entry) && entry.railCode === "edfali") return entry;
  }
  return null;
}

export async function verifyDatalabCredentials(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "datalab-credentials";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/sandbox/overview";
  const response = await ctx.clients.datalab.adminGet("/sandbox/overview");
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; sandbox overview read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(
    response,
    checkId,
    target,
    "admin edge",
    observed,
    evidence,
    ctx,
    target,
  );
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`Data Lab login/overview ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const plane = nonEmptyString(response.body.plane);
  const fakeRails = isRecord(response.body.fakeRails) ? response.body.fakeRails : null;
  const fakeRailsOk = fakeRails !== null && fakeRails.ok === true;
  if (plane !== "SANDBOX") {
    observed.push(`Data Lab admin login succeeded; overview plane=${plane ?? "missing"}`);
    return blockedPlaneMismatch(checkId, observed, evidence, ctx, target);
  }
  observed.push(
    "Data Lab admin login succeeded",
    `plane=${plane}`,
    `fakeRails.ok=${String(fakeRailsOk)}`,
  );
  if (!fakeRailsOk) return failed(checkId, observed, evidence, ctx, target);
  return passed(checkId, observed, evidence, ctx, target);
}

export async function verifyDatalabCaseAReady(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "datalab-case-a-ready";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const linkKey = nonEmptyString(ctx.lastPreparedLinkKey);
  const defaultTarget = "/api/v1/pay/";
  if (linkKey === null) {
    const line = "No prepared link from prepare-case-a exists in this session.";
    observed.push(line);
    evidence.push(staticEvidence("Session prepared link", defaultTarget, line));
    return makeResult(checkId, "BLOCKED", observed, evidence, ctx.now, defaultTarget, {
      reason: line,
      fixHint: "Run Data Lab prepare-case-a first or press Check now on Case A with a fresh sbx_ link.",
    });
  }

  let ok = true;
  const payPath = `/pay/${encodeURIComponent(linkKey)}`;
  const payTarget = `/api/v1${payPath}`;
  const pay = await ctx.clients.datalab.checkoutGet(payPath);
  evidence.push(
    evidenceRow(
      `GET ${payTarget}`,
      payTarget,
      pay,
      pay.ok ? `${shortHttpSummary(pay)}; pay summary read` : shortHttpSummary(pay),
    ),
  );
  let payBlocked = blockedForResponse(pay, checkId, payTarget, "checkout edge", observed, evidence, ctx, payTarget);
  if (payBlocked) return payBlocked;
  if (!pay.ok || pay.status !== 200 || !isRecord(pay.body)) {
    ok = false;
    observed.push(`pay summary ${shortHttpSummary(pay)}`);
  } else {
    const body = pay.body;
    const railCodes = asArray(body.visibleRails)
      .map((entry) => (isRecord(entry) && typeof entry.code === "string" ? entry.code : ""))
      .filter((code) => code.length > 0);
    const hasEdfali = railCodes.includes("edfali");
    observed.push(
      `env=${String(body.env)}`,
      `status=${String(body.status)}`,
      `testMode=${String(body.testMode)}`,
      `amount=${String(body.amount)} ${String(body.currency)}`,
      hasEdfali ? "visible rail edfali" : `visible rails=${railCodes.join(",") || "none"}`,
    );
    if (
      body.env !== "SANDBOX" ||
      body.status !== "PENDING" ||
      body.testMode !== true ||
      body.amount !== "125.0000" ||
      body.currency !== "LYD" ||
      !hasEdfali
    ) {
      ok = false;
    }
  }

  const scenariosTarget = "/api/v1/admin/sandbox/fake-rails/scenarios";
  const scenarios = await ctx.clients.datalab.adminGet("/sandbox/fake-rails/scenarios");
  evidence.push(
    evidenceRow(
      `GET ${scenariosTarget}`,
      scenariosTarget,
      scenarios,
      scenarios.ok ? `${shortHttpSummary(scenarios)}; scenarios read` : shortHttpSummary(scenarios),
    ),
  );
  payBlocked = blockedForResponse(
    scenarios,
    checkId,
    scenariosTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    scenariosTarget,
  );
  if (payBlocked) return payBlocked;
  const edfali =
    scenarios.ok && scenarios.status === 200 ? findEdfaliScenario(scenarios.body) : null;
  if (edfali === null) {
    ok = false;
    observed.push(
      scenarios.ok && scenarios.status === 200
        ? "Edfali scenario missing from Sandbox scenarios."
        : `Edfali scenarios ${shortHttpSummary(scenarios)}`,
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
    observed.push(
      `enabled=${String(enabled)}`,
      `overallFailureChancePercent=${String(failure)}`,
      `SUBMIT weight ${String(submit)}`,
      `timeout-hang weight ${String(timeout)}`,
    );
    if (!(enabled && failure === 100 && submit === 100 && timeout === 100)) ok = false;
  }

  const overviewTarget = "/api/v1/admin/sandbox/overview";
  const overview = await ctx.clients.datalab.adminGet("/sandbox/overview");
  evidence.push(
    evidenceRow(
      `GET ${overviewTarget}`,
      overviewTarget,
      overview,
      overview.ok ? `${shortHttpSummary(overview)}; sandbox overview read` : shortHttpSummary(overview),
    ),
  );
  payBlocked = blockedForResponse(
    overview,
    checkId,
    overviewTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    overviewTarget,
  );
  if (payBlocked) return payBlocked;
  if (!overview.ok || overview.status !== 200 || !isRecord(overview.body)) {
    ok = false;
    observed.push(`overview ${shortHttpSummary(overview)}`);
  } else {
    const plane = nonEmptyString(overview.body.plane);
    if (plane !== "SANDBOX") {
      observed.push(`overview plane=${plane ?? "missing"}`);
      return blockedPlaneMismatch(checkId, observed, evidence, ctx, overviewTarget);
    }
    observed.push(`overview plane=${plane}`);
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, payTarget)
    : failed(checkId, observed, evidence, ctx, payTarget);
}

export async function verifyDatalabCaseBReady(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "datalab-case-b-ready";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const defaultTarget = "/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50";
  let ok = true;

  const lookup = await lookupCanonicalCase(ctx.clients.verifier, true);
  for (const row of lookup.evidence) {
    evidence.push({
      label: sanitizeCaseBReadyText(row.label),
      target: row.target,
      httpStatus: row.httpStatus,
      summary: sanitizeCaseBReadyText(
        row.httpStatus === null ? "case lookup network step" : `HTTP ${row.httpStatus}; case lookup step`,
      ),
    });
  }
  if (lookup.status === "upstream") {
    const path = "/api/v1/admin/aml/cases";
    const blocked = blockedForResponse(
      lookup.response,
      checkId,
      path,
      "admin edge",
      observed,
      evidence,
      ctx,
      defaultTarget,
    );
    if (blocked) return blocked;
    observed.push(`AML case lookup ${shortHttpSummary(lookup.response)}`);
    ok = false;
  } else if (lookup.status === "absent") {
    observed.push("canonical confidential case AML-00021565 not found");
    ok = false;
  } else {
    observed.push("canonical confidential case AML-00021565 found");
  }

  const meTarget = "/api/v1/admin/auth/me";
  const me = await ctx.clients.operator.operatorGet("/auth/me");
  evidence.push(
    evidenceRow(
      `GET ${meTarget}`,
      meTarget,
      me,
      me.ok ? `${shortHttpSummary(me)}; operator session read` : shortHttpSummary(me),
    ),
  );
  const meBlocked = blockedForResponse(
    me,
    checkId,
    meTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    meTarget,
  );
  if (meBlocked) return meBlocked;
  if (!me.ok || me.status !== 200 || !isRecord(me.body) || !isRecord(me.body.principal)) {
    ok = false;
    observed.push(`operator auth/me ${shortHttpSummary(me)}`);
  } else {
    const principal = me.body.principal;
    const roleOk = principal.role === "OPERATOR";
    const authoritiesOk = operatorAuthoritiesValid(principal.authorities);
    observed.push(`operator role=${String(principal.role)}`);
    observed.push(
      authoritiesOk
        ? "operator authorities count=8 with no aml authority"
        : "operator authority set does not match the 8-key non-aml set",
    );
    if (!roleOk || !authoritiesOk) ok = false;
  }

  const paymentsPath = "/payments?page=1&pageSize=1";
  const paymentsTarget = `/api/v1/merchant${paymentsPath}`;
  const payments = await ctx.clients.caseBOwner.merchantGet(paymentsPath);
  evidence.push(
    evidenceRow(
      `GET ${paymentsTarget}`,
      paymentsTarget,
      payments,
      payments.ok ? `${shortHttpSummary(payments)}; merchant payments read` : shortHttpSummary(payments),
    ),
  );
  const paymentsBlocked = blockedForResponse(
    payments,
    checkId,
    paymentsTarget,
    "merchant edge",
    observed,
    evidence,
    ctx,
    paymentsTarget,
  );
  if (paymentsBlocked) return paymentsBlocked;
  if (!payments.ok || payments.status !== 200 || !isRecord(payments.body)) {
    ok = false;
    observed.push(`merchant payments ${shortHttpSummary(payments)}`);
  } else {
    const list = asArray(payments.body.payments);
    const first = list.length > 0 && isRecord(list[0]) ? list[0] : null;
    const bound = first !== null && first.merchantId === CANONICAL_CASE_MERCHANT_ID;
    observed.push(
      bound
        ? "merchant owner bound to the canonical Case B merchant"
        : "merchant owner is not bound to the canonical Case B merchant",
    );
    if (!bound) ok = false;
  }

  const safeObserved = observed.map(sanitizeCaseBReadyText);
  return ok
    ? passed(checkId, safeObserved, evidence, ctx, defaultTarget)
    : failed(checkId, safeObserved, evidence, ctx, defaultTarget);
}
