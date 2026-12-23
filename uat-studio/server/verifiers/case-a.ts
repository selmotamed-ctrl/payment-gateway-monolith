import type { VerificationResult } from "./types.ts";
import {
  asArray,
  blockedForResponse,
  blockedPlaneMismatch,
  evidenceRow,
  failed,
  isRecord,
  moneyEquals,
  nonEmptyString,
  normalizeMoney,
  numberValue,
  passed,
  shortHttpSummary,
  staticEvidence,
  type EvidenceRow,
  type VerifierContext,
} from "./support.ts";

const ATTEMPT_TARGET_PREFIX = "/api/v1/admin/sandbox/mirror/attempts";
const JOURNAL_TARGET_PREFIX = "/api/v1/admin/sandbox/mirror/finance/journal-entries";
const FAKE_RAILS_TARGET = "/api/v1/admin/sandbox/fake-rails/transactions";

const EXPECTED_JOURNAL_LINES: Array<{ account: string; direction: string; amount: string }> = [
  { account: "GATEWAY_CLEARING", direction: "DEBIT", amount: "125.0000" },
  { account: "GATEWAY_FEE_EXPENSE", direction: "DEBIT", amount: "1.5000" },
  { account: "MERCHANT_WALLET", direction: "CREDIT", amount: "121.2500" },
  { account: "PLATFORM_INCOME", direction: "CREDIT", amount: "3.7500" },
  { account: "GATEWAY_FEE_ACCRUAL", direction: "CREDIT", amount: "1.5000" },
];

function findEdfaliScenario(body: unknown): Record<string, unknown> | null {
  if (!isRecord(body)) return null;
  for (const entry of asArray(body.scenarios)) {
    if (isRecord(entry) && entry.railCode === "edfali") return entry;
  }
  return null;
}

function attemptFromBody(body: unknown): Record<string, unknown> | null {
  return isRecord(body) && isRecord(body.attempt) ? body.attempt : null;
}

function stepLogsFromBody(body: unknown): Record<string, unknown>[] {
  if (!isRecord(body)) return [];
  return asArray(body.stepLogs).filter(isRecord);
}

function findFakeRailsRow(body: unknown, reference: string): Record<string, unknown> | null {
  if (!isRecord(body)) return null;
  for (const row of asArray(body.rows)) {
    if (!isRecord(row)) continue;
    const ourReference = row.our_reference;
    if (typeof ourReference === "string" && ourReference.includes(reference)) return row;
  }
  return null;
}

function fakeRailsRowsMatching(body: unknown, reference: string): Record<string, unknown>[] {
  if (!isRecord(body)) return [];
  return asArray(body.rows).filter(
    (row): row is Record<string, unknown> =>
      isRecord(row) &&
      typeof row.our_reference === "string" &&
      row.our_reference.includes(reference),
  );
}

function heldAmountCleared(value: unknown): boolean {
  if (value === null || value === undefined || value === "") return true;
  return moneyEquals(value, "0.0000") || moneyEquals(value, "0");
}

function settledAmountCleared(value: unknown): boolean {
  return value === null || value === undefined;
}

function journalLinesValid(detail: Record<string, unknown>): { ok: boolean; lineCount: number } {
  const rawLines = asArray(detail.lines);
  const lineCount = rawLines.length;
  let ok = detail.balanced === true && lineCount === EXPECTED_JOURNAL_LINES.length;
  if (!moneyEquals(detail.totalDebit, "126.5000") || !moneyEquals(detail.totalCredit, "126.5000")) {
    ok = false;
  }
  const matched = EXPECTED_JOURNAL_LINES.map(() => false);
  for (const raw of rawLines) {
    if (!isRecord(raw)) {
      ok = false;
      continue;
    }
    const gl = isRecord(raw.glAccount) ? raw.glAccount : null;
    const account = gl ? nonEmptyString(gl.accountType) : null;
    const direction = nonEmptyString(raw.direction)?.toUpperCase() ?? null;
    const amount = normalizeMoney(raw.amount);
    const index = EXPECTED_JOURNAL_LINES.findIndex(
      (expected, idx) =>
        !matched[idx] &&
        expected.account === account &&
        expected.direction === direction &&
        expected.amount === amount,
    );
    if (index === -1) {
      ok = false;
    } else {
      matched[index] = true;
    }
  }
  if (matched.some((value) => !value)) ok = false;
  return { ok, lineCount };
}

interface JournalOutcome {
  ok: boolean;
  blocked: VerificationResult | null;
}

async function evaluateResolvedJournal(
  ctx: VerifierContext,
  checkId: string,
  attemptId: string,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<JournalOutcome> {
  const listPath = `/sandbox/mirror/finance/journal-entries?search=${encodeURIComponent(attemptId)}&page=1&pageSize=20`;
  const listTarget = `/api/v1/admin${listPath}`;
  const list = await ctx.clients.verifier.adminGet(listPath);
  evidence.push(
    evidenceRow(
      `GET ${listTarget}`,
      listTarget,
      list,
      list.ok ? `${shortHttpSummary(list)}; journal list read` : shortHttpSummary(list),
    ),
  );
  let blocked = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return { ok: false, blocked };
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    observed.push(`journal list ${shortHttpSummary(list)}`);
    return { ok: false, blocked: null };
  }
  const entries = asArray(list.body.journalEntries);
  const matching = entries.filter(
    (entry): entry is Record<string, unknown> => isRecord(entry) && entry.refId === attemptId,
  );
  if (matching.length !== 1) {
    observed.push(`journal entries for the attempt=${matching.length}`);
    return { ok: false, blocked: null };
  }
  const entryId = nonEmptyString(matching[0].id);
  if (entryId === null) {
    observed.push("journal entry id missing");
    return { ok: false, blocked: null };
  }
  const detailPath = `/sandbox/mirror/finance/journal-entries/${encodeURIComponent(entryId)}`;
  const detailTarget = `${JOURNAL_TARGET_PREFIX}/${encodeURIComponent(entryId)}`;
  const detail = await ctx.clients.verifier.adminGet(detailPath);
  evidence.push(
    evidenceRow(
      `GET ${detailTarget}`,
      detailTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; journal detail read` : shortHttpSummary(detail),
    ),
  );
  blocked = blockedForResponse(detail, checkId, detailTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return { ok: false, blocked };
  if (!detail.ok || detail.status !== 200 || !isRecord(detail.body)) {
    observed.push(`journal detail ${shortHttpSummary(detail)}`);
    return { ok: false, blocked: null };
  }
  const lines = journalLinesValid(detail.body);
  observed.push(
    `journal entries for the attempt=1`,
    `journal balanced=${String(detail.body.balanced)} totalDebit=${String(detail.body.totalDebit)} totalCredit=${String(detail.body.totalCredit)} lines=${lines.lineCount}`,
    `journal five expected lines matched=${String(lines.ok)}`,
  );
  return { ok: lines.ok, blocked: null };
}

export async function verifyCaseAReady(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-ready";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const defaultTarget = "/api/v1/pay/";
  const linkKey = nonEmptyString(params.linkKey) ?? nonEmptyString(ctx.lastPreparedLinkKey);
  if (linkKey === null) {
    const line = "No prepared link key in this session; paste your sbx_ link key or run Data Lab prepare-case-a.";
    observed.push(line);
    evidence.push(staticEvidence("Prepared link key", defaultTarget, line));
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }

  let ok = true;
  const payPath = `/pay/${encodeURIComponent(linkKey)}`;
  const payTarget = `/api/v1${payPath}`;
  const pay = await ctx.clients.verifier.checkoutGet(payPath);
  evidence.push(
    evidenceRow(
      `GET ${payTarget}`,
      payTarget,
      pay,
      pay.ok ? `${shortHttpSummary(pay)}; pay summary read` : shortHttpSummary(pay),
    ),
  );
  let blocked = blockedForResponse(pay, checkId, payTarget, "checkout edge", observed, evidence, ctx, payTarget);
  if (blocked) return blocked;
  if (!pay.ok || pay.status !== 200 || !isRecord(pay.body)) {
    ok = false;
    observed.push(`pay summary HTTP ${pay.status} ${pay.code ?? ""}`.trim());
  } else {
    const body = pay.body;
    const railCodes = asArray(body.visibleRails)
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

  const overviewTarget = "/api/v1/admin/sandbox/overview";
  const overview = await ctx.clients.verifier.adminGet("/sandbox/overview");
  evidence.push(
    evidenceRow(
      `GET ${overviewTarget}`,
      overviewTarget,
      overview,
      overview.ok ? `${shortHttpSummary(overview)}; sandbox overview read` : shortHttpSummary(overview),
    ),
  );
  blocked = blockedForResponse(overview, checkId, overviewTarget, "admin edge", observed, evidence, ctx, overviewTarget);
  if (blocked) return blocked;
  if (!overview.ok || overview.status !== 200 || !isRecord(overview.body)) {
    ok = false;
    observed.push(`overview HTTP ${overview.status}`);
  } else {
    const plane = nonEmptyString(overview.body.plane);
    if (plane !== "SANDBOX") {
      observed.push(`overview plane=${plane ?? "missing"}`);
      return blockedPlaneMismatch(checkId, observed, evidence, ctx, overviewTarget);
    }
    const fakeRailsOk =
      isRecord(overview.body.fakeRails) && overview.body.fakeRails.ok === true;
    observed.push(`overview plane=${plane}`, `fakeRails.ok=${String(fakeRailsOk)}`);
  }

  const scenariosTarget = "/api/v1/admin/sandbox/fake-rails/scenarios";
  const scenarios = await ctx.clients.verifier.adminGet("/sandbox/fake-rails/scenarios");
  evidence.push(
    evidenceRow(
      `GET ${scenariosTarget}`,
      scenariosTarget,
      scenarios,
      scenarios.ok ? `${shortHttpSummary(scenarios)}; scenarios read` : shortHttpSummary(scenarios),
    ),
  );
  blocked = blockedForResponse(scenarios, checkId, scenariosTarget, "admin edge", observed, evidence, ctx, scenariosTarget);
  if (blocked) return blocked;
  const edfali = scenarios.ok && scenarios.status === 200 ? findEdfaliScenario(scenarios.body) : null;
  if (edfali === null) {
    ok = false;
    observed.push(
      scenarios.ok && scenarios.status === 200
        ? "Edfali scenario missing from Sandbox scenarios."
        : `Edfali scenarios HTTP ${scenarios.status}`,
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

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseAInitiate(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-initiate";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const linkKey = params.linkKey ?? "";
  const attemptId = params.attemptId ?? "";
  const defaultTarget = `/api/v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}`;

  const logsPath = `/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}`;
  const logsTarget = `/api/v1${logsPath}`;
  const logs = await ctx.clients.verifier.checkoutGet(logsPath);
  evidence.push(
    evidenceRow(
      `GET ${logsTarget}`,
      logsTarget,
      logs,
      logs.ok ? `${shortHttpSummary(logs)}; checkout attempt log read` : shortHttpSummary(logs),
    ),
  );
  let blocked = blockedForResponse(logs, checkId, logsTarget, "checkout edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  const attemptTarget = `${ATTEMPT_TARGET_PREFIX}/${encodeURIComponent(attemptId)}`;
  const attemptPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
  const detail = await ctx.clients.verifier.adminGet(attemptPath);
  evidence.push(
    evidenceRow(
      `GET ${attemptTarget}`,
      attemptTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
    ),
  );
  blocked = blockedForResponse(detail, checkId, attemptTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  let ok = true;
  const logsStatus = logs.ok && logs.status === 200 && isRecord(logs.body) ? nonEmptyString(logs.body.status) : null;
  observed.push(`checkout log status=${logsStatus ?? "missing"}`);
  if (logsStatus !== "AWAITING_CUSTOMER") ok = false;

  const attempt = detail.ok && detail.status === 200 ? attemptFromBody(detail.body) : null;
  if (attempt === null) {
    ok = false;
    observed.push(`attempt detail ${shortHttpSummary(detail)}`);
  } else {
    const status = nonEmptyString(attempt.status);
    const requestedAmount = normalizeMoney(attempt.requestedAmount);
    const currency = nonEmptyString(attempt.currency);
    const hasLedger = attempt.ledgerEntryId !== null && attempt.ledgerEntryId !== undefined;
    const stepLogs = stepLogsFromBody(detail.body);
    const hasInitiate = stepLogs.some(
      (step) =>
        nonEmptyString(step.phase)?.toUpperCase() === "INITIATE" &&
        numberValue(step.httpStatus) === 200,
    );
    observed.push(
      `attempt.status=${status ?? "missing"}`,
      `requestedAmount=${requestedAmount ?? "missing"} ${currency ?? "missing"}`,
      `ledgerEntryId=${hasLedger ? "present" : "null"}`,
      `INITIATE HTTP 200 step=${hasInitiate ? "present" : "missing"}`,
    );
    if (
      status !== "AWAITING_CUSTOMER" ||
      requestedAmount !== "125.0000" ||
      currency !== "LYD" ||
      hasLedger ||
      !hasInitiate
    ) {
      ok = false;
    }
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseATimeout(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-timeout";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const linkKey = params.linkKey ?? "";
  const attemptId = params.attemptId ?? "";
  const defaultTarget = `/api/v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}`;

  const logsPath = `/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}`;
  const logsTarget = `/api/v1${logsPath}`;
  const logs = await ctx.clients.verifier.checkoutGet(logsPath);
  evidence.push(
    evidenceRow(
      `GET ${logsTarget}`,
      logsTarget,
      logs,
      logs.ok ? `${shortHttpSummary(logs)}; checkout attempt log read` : shortHttpSummary(logs),
    ),
  );
  let blocked = blockedForResponse(logs, checkId, logsTarget, "checkout edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  const attemptTarget = `${ATTEMPT_TARGET_PREFIX}/${encodeURIComponent(attemptId)}`;
  const attemptPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
  const detail = await ctx.clients.verifier.adminGet(attemptPath);
  evidence.push(
    evidenceRow(
      `GET ${attemptTarget}`,
      attemptTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
    ),
  );
  blocked = blockedForResponse(detail, checkId, attemptTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  const logsStatus = logs.ok && logs.status === 200 && isRecord(logs.body) ? nonEmptyString(logs.body.status) : null;
  const attempt = detail.ok && detail.status === 200 ? attemptFromBody(detail.body) : null;
  const attemptStatus = attempt ? nonEmptyString(attempt.status) : null;
  const canonicalError = attempt ? nonEmptyString(attempt.canonicalError) : null;
  const stepLogs = detail.ok && detail.status === 200 ? stepLogsFromBody(detail.body) : [];
  const submitSteps = stepLogs.filter(
    (step) => nonEmptyString(step.phase)?.toUpperCase() === "SUBMIT",
  );
  const hasSubmit504 = submitSteps.some((step) => numberValue(step.httpStatus) === 504);
  const hasSubmit504Unknown = submitSteps.some(
    (step) =>
      numberValue(step.httpStatus) === 504 &&
      nonEmptyString(step.outcome)?.toUpperCase() === "UNKNOWN",
  );
  const hasPublicOutputs =
    attempt !== null && Object.prototype.hasOwnProperty.call(attempt, "publicOutputs");

  observed.push(
    `checkout log status=${logsStatus ?? "missing"}`,
    `attempt.status=${attemptStatus ?? "missing"}`,
    `canonicalError=${canonicalError ?? "missing"}`,
    `publicOutputs key=${hasPublicOutputs ? "present" : "absent"}`,
    `SUBMIT HTTP 504 outcome UNKNOWN step=${hasSubmit504Unknown ? "present" : "missing"}`,
  );

  if (attemptStatus === "VERIFYING" && hasSubmit504) {
    return failed(checkId, observed, evidence, ctx, defaultTarget, {
      reason:
        "attempt is VERIFYING: the poll-race fix from WP-08 is not deployed or a concurrent inquiry won.",
      fixHint:
        "Rerun Action 2 on a fresh Sandbox link after WP-08 is deployed; do not resend confirm.",
    });
  }

  const ok =
    logsStatus === "UNKNOWN" &&
    attempt !== null &&
    attemptStatus === "UNKNOWN" &&
    canonicalError !== null &&
    canonicalError.startsWith("MISSING_REQUIRED_OUTPUT") &&
    hasSubmit504Unknown;

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseANoCharge(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-no-charge";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const attemptId = params.attemptId ?? "";
  const reference = params.reference ?? "";
  const attemptTarget = `${ATTEMPT_TARGET_PREFIX}/${encodeURIComponent(attemptId)}`;
  const defaultTarget = attemptTarget;

  const attemptPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
  const detail = await ctx.clients.verifier.adminGet(attemptPath);
  evidence.push(
    evidenceRow(
      `GET ${attemptTarget}`,
      attemptTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
    ),
  );
  let blocked = blockedForResponse(detail, checkId, attemptTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  let ok = true;
  const attempt = detail.ok && detail.status === 200 ? attemptFromBody(detail.body) : null;
  if (attempt === null) {
    ok = false;
    observed.push(`attempt detail ${shortHttpSummary(detail)}`);
  } else {
    const status = nonEmptyString(attempt.status);
    const hasLedger = attempt.ledgerEntryId !== null && attempt.ledgerEntryId !== undefined;
    observed.push(
      `attempt.status=${status ?? "missing"}`,
      `ledgerEntryId=${hasLedger ? "present" : "null"}`,
    );
    if (hasLedger) ok = false;
  }

  const journalPath = `/sandbox/mirror/finance/journal-entries?search=${encodeURIComponent(attemptId)}&page=1&pageSize=20`;
  const journalTarget = `/api/v1/admin${journalPath}`;
  const journal = await ctx.clients.verifier.adminGet(journalPath);
  evidence.push(
    evidenceRow(
      `GET ${journalTarget}`,
      journalTarget,
      journal,
      journal.ok ? `${shortHttpSummary(journal)}; journal list read` : shortHttpSummary(journal),
    ),
  );
  blocked = blockedForResponse(journal, checkId, journalTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  if (!journal.ok || journal.status !== 200 || !isRecord(journal.body)) {
    ok = false;
    observed.push(`journal list ${shortHttpSummary(journal)}`);
  } else {
    const total = numberValue(journal.body.total);
    const entries = asArray(journal.body.journalEntries);
    observed.push(`journal entries total=${String(total)} count=${entries.length}`);
    if (total !== 0 || entries.length !== 0) ok = false;
  }

  const txPath = `/sandbox/fake-rails/transactions?reference=${encodeURIComponent(reference)}&limit=20`;
  const txTarget = `/api/v1/admin${txPath}`;
  const txs = await ctx.clients.verifier.adminGet(txPath);
  evidence.push(
    evidenceRow(
      `GET ${txTarget}`,
      txTarget,
      txs,
      txs.ok ? `${shortHttpSummary(txs)}; Fake Rails transactions read` : shortHttpSummary(txs),
    ),
  );
  blocked = blockedForResponse(txs, checkId, txTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  if (!txs.ok || txs.status !== 200 || !isRecord(txs.body)) {
    ok = false;
    observed.push(`Fake Rails transactions ${shortHttpSummary(txs)}`);
  } else {
    const plane = nonEmptyString(txs.body.plane);
    const row = findFakeRailsRow(txs.body, reference);
    if (row === null) {
      ok = false;
      observed.push(`Fake Rails row for reference missing; plane=${plane ?? "missing"}`);
    } else {
      const status = nonEmptyString(row.status);
      const heldOk = moneyEquals(row.held_amount_lyd, "125.0000");
      const settledCleared = settledAmountCleared(row.settled_amount_lyd);
      observed.push(
        `Fake Rails plane=${plane ?? "missing"}`,
        `Fake Rails row status=${status ?? "missing"} held=${String(row.held_amount_lyd)} settled=${String(row.settled_amount_lyd)}`,
      );
      if (status !== "AWAITING_ACTION" || !heldOk || !settledCleared) ok = false;
    }
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseAHealthyScenario(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-healthy-scenario";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/sandbox/fake-rails/scenarios";
  const scenarios = await ctx.clients.verifier.adminGet("/sandbox/fake-rails/scenarios");
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      scenarios,
      scenarios.ok ? `${shortHttpSummary(scenarios)}; scenarios read` : shortHttpSummary(scenarios),
    ),
  );
  const blocked = blockedForResponse(scenarios, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  let ok = true;
  const edfali = scenarios.ok && scenarios.status === 200 ? findEdfaliScenario(scenarios.body) : null;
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
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyCaseABankApprove(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-bank-approve";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const attemptId = params.attemptId ?? "";
  const reference = params.reference ?? "";
  const attemptTarget = `${ATTEMPT_TARGET_PREFIX}/${encodeURIComponent(attemptId)}`;
  const txPath = `/sandbox/fake-rails/transactions?reference=${encodeURIComponent(reference)}&limit=20`;
  const txTarget = `/api/v1/admin${txPath}`;
  const defaultTarget = txTarget;

  const txs = await ctx.clients.verifier.adminGet(txPath);
  evidence.push(
    evidenceRow(
      `GET ${txTarget}`,
      txTarget,
      txs,
      txs.ok ? `${shortHttpSummary(txs)}; Fake Rails transactions read` : shortHttpSummary(txs),
    ),
  );
  let blocked = blockedForResponse(txs, checkId, txTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  let ok = true;
  if (!txs.ok || txs.status !== 200 || !isRecord(txs.body)) {
    ok = false;
    observed.push(`Fake Rails transactions ${shortHttpSummary(txs)}`);
  } else {
    const plane = nonEmptyString(txs.body.plane);
    const row = findFakeRailsRow(txs.body, reference);
    if (row === null) {
      ok = false;
      observed.push(`Fake Rails row for reference missing; plane=${plane ?? "missing"}`);
    } else {
      const status = nonEmptyString(row.status);
      const settledOk = moneyEquals(row.settled_amount_lyd, "125.0000");
      const heldDisplayOk =
        row.held_amount_lyd === null ||
        row.held_amount_lyd === undefined ||
        row.held_amount_lyd === "" ||
        moneyEquals(row.held_amount_lyd, "0") ||
        moneyEquals(row.held_amount_lyd, "125.0000");
      observed.push(
        `Fake Rails plane=${plane ?? "missing"}`,
        `Fake Rails row status=${status ?? "missing"} settled=${String(row.settled_amount_lyd)} held=${String(row.held_amount_lyd)}`,
      );
      if (status !== "PAID" || !settledOk || !heldDisplayOk) ok = false;
    }
  }

  const attemptPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
  const detail = await ctx.clients.verifier.adminGet(attemptPath);
  evidence.push(
    evidenceRow(
      `GET ${attemptTarget}`,
      attemptTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
    ),
  );
  blocked = blockedForResponse(detail, checkId, attemptTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  const attempt = detail.ok && detail.status === 200 ? attemptFromBody(detail.body) : null;
  if (attempt === null) {
    ok = false;
    observed.push(`attempt detail ${shortHttpSummary(detail)}`);
  } else {
    const status = nonEmptyString(attempt.status);
    const hasLedger = attempt.ledgerEntryId !== null && attempt.ledgerEntryId !== undefined;
    observed.push(
      `attempt.status=${status ?? "missing"}`,
      `attempt.ledgerEntryId=${hasLedger ? "present" : "null"}`,
    );
    if (status === null) ok = false;
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseAResolved(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-resolved";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const attemptId = params.attemptId ?? "";
  const attemptTarget = `${ATTEMPT_TARGET_PREFIX}/${encodeURIComponent(attemptId)}`;
  const defaultTarget = attemptTarget;

  const attemptPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
  const detail = await ctx.clients.verifier.adminGet(attemptPath);
  evidence.push(
    evidenceRow(
      `GET ${attemptTarget}`,
      attemptTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
    ),
  );
  let blocked = blockedForResponse(detail, checkId, attemptTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  let ok = true;
  const attempt = detail.ok && detail.status === 200 ? attemptFromBody(detail.body) : null;
  if (attempt === null) {
    ok = false;
    observed.push(`attempt detail ${shortHttpSummary(detail)}`);
  } else {
    const status = nonEmptyString(attempt.status);
    const ledgerId = nonEmptyString(attempt.ledgerEntryId);
    const requestedAmount = normalizeMoney(attempt.requestedAmount);
    const providerReference = nonEmptyString(attempt.providerReference);
    const canonicalError = nonEmptyString(attempt.canonicalError);
    observed.push(
      `attempt.status=${status ?? "missing"}`,
      `ledgerEntryId=${ledgerId ? "present" : "missing"}`,
      `requestedAmount=${requestedAmount ?? "missing"}`,
      `providerReference=${providerReference ? "present" : "absent"}`,
      `canonicalError=${canonicalError ?? "null"}`,
    );
    if (status !== "SUCCEEDED" || ledgerId === null || requestedAmount !== "125.0000") ok = false;
  }

  const journal = await evaluateResolvedJournal(
    ctx,
    checkId,
    attemptId,
    observed,
    evidence,
    defaultTarget,
  );
  if (journal.blocked) return journal.blocked;
  if (!journal.ok) ok = false;

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseAReplay(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-a-replay";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const attemptId = params.attemptId ?? "";
  const attemptTarget = `${ATTEMPT_TARGET_PREFIX}/${encodeURIComponent(attemptId)}`;
  const defaultTarget = attemptTarget;

  const attemptPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
  const detail = await ctx.clients.verifier.adminGet(attemptPath);
  evidence.push(
    evidenceRow(
      `GET ${attemptTarget}`,
      attemptTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
    ),
  );
  let blocked = blockedForResponse(detail, checkId, attemptTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;

  let ok = true;
  let linkId: string | null = null;
  let reference: string | null = nonEmptyString(params.reference);
  const attempt = detail.ok && detail.status === 200 ? attemptFromBody(detail.body) : null;
  if (attempt === null) {
    ok = false;
    observed.push(`attempt detail ${shortHttpSummary(detail)}`);
  } else {
    const status = nonEmptyString(attempt.status);
    const attemptReference = nonEmptyString(attempt.reference);
    const attemptLinkId = nonEmptyString(attempt.linkId);
    const group = isRecord(detail.body) && isRecord(detail.body.attemptGroup) ? detail.body.attemptGroup : null;
    const successCount = group ? numberValue(group.successCount) : null;
    if (reference === null) reference = attemptReference;
    linkId = attemptLinkId;
    observed.push(
      `attempt.status=${status ?? "missing"}`,
      `attempt.reference=${attemptReference ? "present" : "missing"}`,
      `attempt.linkId=${attemptLinkId ? "present" : "missing"}`,
      `attemptGroup.successCount=${String(successCount)}`,
    );
    if (status !== "SUCCEEDED" || attemptReference === null || attemptLinkId === null || successCount !== 1) {
      ok = false;
    }
  }

  if (linkId !== null) {
    const linkPath = `/sandbox/mirror/transactions?linkId=${encodeURIComponent(linkId)}&page=1&pageSize=20`;
    const linkTarget = `/api/v1/admin${linkPath}`;
    const linkList = await ctx.clients.verifier.adminGet(linkPath);
    evidence.push(
      evidenceRow(
        `GET ${linkTarget}`,
        linkTarget,
        linkList,
        linkList.ok ? `${shortHttpSummary(linkList)}; link transactions read` : shortHttpSummary(linkList),
      ),
    );
    blocked = blockedForResponse(linkList, checkId, linkTarget, "admin edge", observed, evidence, ctx, defaultTarget);
    if (blocked) return blocked;
    if (!linkList.ok || linkList.status !== 200 || !isRecord(linkList.body)) {
      ok = false;
      observed.push(`link transactions ${shortHttpSummary(linkList)}`);
    } else {
      const rows = asArray(linkList.body.transactions);
      const totalVal = numberValue(linkList.body.total);
      const oneRow =
        rows.length === 1 &&
        isRecord(rows[0]) &&
        rows[0].id === attemptId &&
        (totalVal === null || totalVal === 1);
      observed.push(`link attempt rows=${rows.length} total=${String(totalVal)} oneAttempt=${String(oneRow)}`);
      if (!oneRow) ok = false;
    }
  } else {
    ok = false;
    observed.push("attempt.linkId missing; link attempt list not checked");
  }

  const journal = await evaluateResolvedJournal(
    ctx,
    checkId,
    attemptId,
    observed,
    evidence,
    defaultTarget,
  );
  if (journal.blocked) return journal.blocked;
  if (!journal.ok) ok = false;

  if (reference !== null) {
    const txPath = `/sandbox/fake-rails/transactions?reference=${encodeURIComponent(reference)}&limit=20`;
    const txTarget = `/api/v1/admin${txPath}`;
    const txs = await ctx.clients.verifier.adminGet(txPath);
    evidence.push(
      evidenceRow(
        `GET ${txTarget}`,
        txTarget,
        txs,
        txs.ok ? `${shortHttpSummary(txs)}; Fake Rails transactions read` : shortHttpSummary(txs),
      ),
    );
    blocked = blockedForResponse(txs, checkId, txTarget, "admin edge", observed, evidence, ctx, defaultTarget);
    if (blocked) return blocked;
    if (!txs.ok || txs.status !== 200 || !isRecord(txs.body)) {
      ok = false;
      observed.push(`Fake Rails transactions ${shortHttpSummary(txs)}`);
    } else {
      const matching = fakeRailsRowsMatching(txs.body, reference);
      const rowStatus = matching.length === 1 ? nonEmptyString(matching[0].status) : null;
      observed.push(
        `Fake Rails transactions for reference=${matching.length}${rowStatus ? ` status=${rowStatus}` : ""}`,
      );
      if (matching.length !== 1) ok = false;
    }
  } else {
    ok = false;
    observed.push("reference missing; Fake Rails transaction not checked");
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}
