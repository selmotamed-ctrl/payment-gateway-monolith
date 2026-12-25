import { EMULATED_PROVIDERS } from "../../catalog/providers.ts";
import type { VerificationResult } from "./types.ts";
import {
  asArray,
  blockedForResponse,
  evidenceRow,
  failed,
  isRecord,
  nonEmptyString,
  numberValue,
  passed,
  shortHttpSummary,
  type EvidenceRow,
  type VerifierContext,
} from "./support.ts";
import { portalBase } from "../credentials.ts";
import { operatorAuthoritiesValid } from "../datalab/preflight.ts";

function looksLikeHtml(value: unknown): boolean {
  return (
    typeof value === "string" &&
    value.trim().length > 0 &&
    /<(?:!doctype|html|head|body)\b/i.test(value)
  );
}

export async function verifyAreaA01JobsOutbox(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a01-jobs-outbox";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/system/jobs-outbox/summary";
  const response = await ctx.clients.verifier.adminGet("/system/jobs-outbox/summary");
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; jobs-outbox summary read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`jobs-outbox summary ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const body = response.body;
  const unpublished = numberValue(body.unpublishedOutbox);
  const auditQueued = numberValue(body.auditOutboxQueued);
  const jobs24h = isRecord(body.jobs24h);
  const failedNotifications = numberValue(body.failedNotifications);
  const ledger = isRecord(body.ledger);
  observed.push(
    `unpublishedOutbox=${String(unpublished)}`,
    `auditOutboxQueued=${String(auditQueued)}`,
    `jobs24h present=${String(jobs24h)}`,
    `failedNotifications=${String(failedNotifications)}`,
    `ledger present=${String(ledger)}`,
  );
  const ok =
    unpublished !== null && auditQueued !== null && jobs24h && failedNotifications !== null && ledger;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA02Routes(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a02-routes";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const summaryTarget = "/api/v1/admin/routes/summary";
  const listTarget = "/api/v1/admin/routes?page=1&pageSize=30";
  let ok = true;

  const summary = await ctx.clients.verifier.adminGet("/routes/summary");
  evidence.push(evidenceRow(`GET ${summaryTarget}`, summaryTarget, summary, shortHttpSummary(summary)));
  let blocked = blockedForResponse(summary, checkId, summaryTarget, "admin edge", observed, evidence, ctx, summaryTarget);
  if (blocked) return blocked;
  if (!summary.ok || summary.status !== 200 || !isRecord(summary.body)) {
    ok = false;
    observed.push(`routes summary ${shortHttpSummary(summary)}`);
  } else {
    const total = numberValue(summary.body.total);
    const byStatus = isRecord(summary.body.byStatus);
    const byHealth = isRecord(summary.body.byHealth);
    observed.push(
      `summary total=${String(total)}`,
      `byStatus present=${String(byStatus)}`,
      `byHealth present=${String(byHealth)}`,
    );
    if (total !== 20 || !byHealth) ok = false;
  }

  const list = await ctx.clients.verifier.adminGet("/routes?page=1&pageSize=30");
  evidence.push(evidenceRow(`GET ${listTarget}`, listTarget, list, shortHttpSummary(list)));
  blocked = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blocked) return blocked;
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    ok = false;
    observed.push(`routes list ${shortHttpSummary(list)}`);
  } else {
    const routes = asArray(list.body.routes).filter(isRecord);
    const activeWithHealth = routes.filter(
      (route) =>
        route.status === "ACTIVE" && nonEmptyString(route.effectiveHealthState) !== null,
    );
    observed.push(
      `routes count=${routes.length}`,
      `active routes with effectiveHealthState=${activeWithHealth.length}`,
    );
    if (activeWithHealth.length < 1) ok = false;
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, listTarget)
    : failed(checkId, observed, evidence, ctx, listTarget);
}

export async function verifyAreaA03Merchants(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a03-merchants";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const summaryTarget = "/api/v1/admin/merchants/summary";
  const listTarget = "/api/v1/admin/merchants?page=1&pageSize=100&search=Development";
  let ok = true;

  const summary = await ctx.clients.verifier.adminGet("/merchants/summary");
  evidence.push(evidenceRow(`GET ${summaryTarget}`, summaryTarget, summary, shortHttpSummary(summary)));
  let blocked = blockedForResponse(summary, checkId, summaryTarget, "admin edge", observed, evidence, ctx, summaryTarget);
  if (blocked) return blocked;
  if (!summary.ok || summary.status !== 200 || !isRecord(summary.body)) {
    ok = false;
    observed.push(`merchants summary ${shortHttpSummary(summary)}`);
  } else {
    const wrapper = isRecord(summary.body.summary) ? summary.body.summary : null;
    const total = wrapper ? numberValue(wrapper.total) : null;
    const byStatus = wrapper ? isRecord(wrapper.byStatus) : false;
    observed.push(
      `summary.total=${String(total)}`,
      `summary.byStatus present=${String(byStatus)}`,
    );
    if (total === null || total <= 0 || !byStatus) ok = false;
  }

  const list = await ctx.clients.verifier.adminGet("/merchants?page=1&pageSize=100&search=Development");
  evidence.push(evidenceRow(`GET ${listTarget}`, listTarget, list, shortHttpSummary(list)));
  blocked = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blocked) return blocked;
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    ok = false;
    observed.push(`merchants list ${shortHttpSummary(list)}`);
  } else {
    const merchants = asArray(list.body.merchants).filter(isRecord);
    const row = merchants.find((merchant) => merchant.tradeName === "Development Test Merchant") ?? null;
    if (row === null) {
      ok = false;
      observed.push("Development Test Merchant not found");
    } else {
      const status = nonEmptyString(row.status);
      const hasKybKey = Object.prototype.hasOwnProperty.call(row, "kybStatus");
      const kybStatus = hasKybKey ? nonEmptyString(row.kybStatus) : null;
      observed.push(
        `merchant tradeName=Development Test Merchant status=${status ?? "missing"}`,
        `kybStatus=${hasKybKey ? String(kybStatus ?? "null") : "key absent"}`,
      );
      if (status !== "ACTIVE" || kybStatus !== "VERIFIED") ok = false;
    }
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, listTarget)
    : failed(checkId, observed, evidence, ctx, listTarget);
}

export async function verifyAreaA04PaySummary(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a04-pay-summary";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const linkKey = nonEmptyString(params.linkKey) ?? "PLSYNTHV0000519";
  const path = `/pay/${encodeURIComponent(linkKey)}`;
  const target = `/api/v1${path}`;
  const response = await ctx.clients.verifier.checkoutGet(path);
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; pay summary read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, target, "checkout edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`pay summary ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const body = response.body;
  const visibleRails = asArray(body.visibleRails);
  const currency = nonEmptyString(body.currency);
  const status = nonEmptyString(body.status);
  observed.push(
    `status=${status ?? "missing"}`,
    `currency=${currency ?? "missing"}`,
    `visibleRails=${visibleRails.length}`,
  );
  const ok = visibleRails.length > 0 && currency === "LYD" && status !== null;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA05Transactions(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a05-transactions";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const listTarget = "/api/v1/admin/transactions?page=1&pageSize=1";
  const summaryTarget = "/api/v1/admin/transactions/summary";
  let ok = true;

  const list = await ctx.clients.verifier.adminGet("/transactions?page=1&pageSize=1");
  evidence.push(evidenceRow(`GET ${listTarget}`, listTarget, list, shortHttpSummary(list)));
  let blocked = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blocked) return blocked;
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    ok = false;
    observed.push(`transactions list ${shortHttpSummary(list)}`);
  } else {
    const total = numberValue(list.body.total);
    const rows = asArray(list.body.transactions);
    observed.push(`transactions total=${String(total)} rows=${rows.length}`);
    if (total === null || total <= 0 || !Array.isArray(list.body.transactions)) ok = false;
  }

  const summary = await ctx.clients.verifier.adminGet("/transactions/summary");
  evidence.push(evidenceRow(`GET ${summaryTarget}`, summaryTarget, summary, shortHttpSummary(summary)));
  blocked = blockedForResponse(summary, checkId, summaryTarget, "admin edge", observed, evidence, ctx, summaryTarget);
  if (blocked) return blocked;
  if (!summary.ok || summary.status !== 200 || !isRecord(summary.body)) {
    ok = false;
    observed.push(`transactions summary ${shortHttpSummary(summary)}`);
  } else {
    const body = summary.body;
    const total24h = numberValue(body.total24h);
    const settled24h = numberValue(body.settled24h);
    const failed24h = numberValue(body.failed24h);
    observed.push(
      `total24h=${String(total24h)}`,
      `settled24h=${String(settled24h)}`,
      `failed24h=${String(failed24h)}`,
    );
    if (total24h === null || settled24h === null || failed24h === null) ok = false;
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, summaryTarget)
    : failed(checkId, observed, evidence, ctx, summaryTarget);
}

export async function verifyAreaA06JournalEntry(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a06-journal-entry";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const listTarget = "/api/v1/admin/finance/journal-entries?page=1&pageSize=1";
  const list = await ctx.clients.verifier.adminGet("/finance/journal-entries?page=1&pageSize=1");
  evidence.push(evidenceRow(`GET ${listTarget}`, listTarget, list, shortHttpSummary(list)));
  const blockedList = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blockedList) return blockedList;
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    observed.push(`journal entries list ${shortHttpSummary(list)}`);
    return failed(checkId, observed, evidence, ctx, listTarget);
  }
  const entries = asArray(list.body.journalEntries).filter(isRecord);
  const first = entries.length > 0 ? entries[0] : null;
  const entryId = first ? nonEmptyString(first.id) : null;
  if (entryId === null) {
    observed.push("journal entries list has no entry id");
    return failed(checkId, observed, evidence, ctx, listTarget);
  }
  observed.push(`newest journal entry id present; entries=${entries.length}`);
  const detailPath = `/finance/journal-entries/${encodeURIComponent(entryId)}`;
  const detailTarget = `/api/v1/admin${detailPath}`;
  const detail = await ctx.clients.verifier.adminGet(detailPath);
  evidence.push(evidenceRow(`GET ${detailTarget}`, detailTarget, detail, shortHttpSummary(detail)));
  const blockedDetail = blockedForResponse(detail, checkId, detailTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blockedDetail) return blockedDetail;
  if (!detail.ok || detail.status !== 200 || !isRecord(detail.body)) {
    observed.push(`journal entry detail ${shortHttpSummary(detail)}`);
    return failed(checkId, observed, evidence, ctx, listTarget);
  }
  const body = detail.body;
  const balanced = body.balanced === true;
  const totalDebit = nonEmptyString(body.totalDebit);
  const totalCredit = nonEmptyString(body.totalCredit);
  observed.push(
    `newest entry balanced=${String(balanced)} totalDebit=${totalDebit ?? "missing"} totalCredit=${totalCredit ?? "missing"}`,
  );
  const ok = balanced && totalDebit !== null && totalCredit !== null;
  return ok
    ? passed(checkId, observed, evidence, ctx, listTarget)
    : failed(checkId, observed, evidence, ctx, listTarget);
}

export async function verifyAreaA07Cashouts(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a07-cashouts";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const listTarget = "/api/v1/admin/cashouts?page=1&pageSize=1";
  const summaryTarget = "/api/v1/admin/cashouts/summary";
  let ok = true;

  const list = await ctx.clients.verifier.adminGet("/cashouts?page=1&pageSize=1");
  evidence.push(evidenceRow(`GET ${listTarget}`, listTarget, list, shortHttpSummary(list)));
  let blocked = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blocked) return blocked;
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    ok = false;
    observed.push(`cashouts list ${shortHttpSummary(list)}`);
  } else {
    const total = numberValue(list.body.total);
    const rows = asArray(list.body.cashouts);
    observed.push(`cashouts total=${String(total)} rows=${rows.length}`);
    if (total === null || total <= 0 || !Array.isArray(list.body.cashouts)) ok = false;
  }

  const summary = await ctx.clients.verifier.adminGet("/cashouts/summary");
  evidence.push(evidenceRow(`GET ${summaryTarget}`, summaryTarget, summary, shortHttpSummary(summary)));
  blocked = blockedForResponse(summary, checkId, summaryTarget, "admin edge", observed, evidence, ctx, summaryTarget);
  if (blocked) return blocked;
  if (!summary.ok || summary.status !== 200 || !isRecord(summary.body)) {
    ok = false;
    observed.push(`cashouts summary ${shortHttpSummary(summary)}`);
  } else {
    const totalOpen = numberValue(summary.body.totalOpen);
    const pendingCount = numberValue(summary.body.pendingCount);
    observed.push(`totalOpen=${String(totalOpen)} pendingCount=${String(pendingCount)}`);
    if (totalOpen === null || pendingCount === null) ok = false;
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, summaryTarget)
    : failed(checkId, observed, evidence, ctx, summaryTarget);
}

export async function verifyAreaA08Approvals(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a08-approvals";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/approvals/summary";
  const response = await ctx.clients.verifier.adminGet("/approvals/summary");
  evidence.push(evidenceRow(`GET ${target}`, target, response, shortHttpSummary(response)));
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`approvals summary ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const body = response.body;
  const totalPending = numberValue(body.totalPending);
  const byState = isRecord(body.byState);
  const byDomainRaw = body.byDomain;
  const byDomainValid =
    Array.isArray(byDomainRaw) &&
    byDomainRaw.length > 0 &&
    byDomainRaw.every(
      (entry) =>
        isRecord(entry) &&
        nonEmptyString(entry.domain) !== null &&
        numberValue(entry.count) !== null,
    );
  observed.push(
    `totalPending=${String(totalPending)}`,
    `byState present=${String(byState)}`,
    `byDomain array=${String(Array.isArray(byDomainRaw))} entries=${Array.isArray(byDomainRaw) ? byDomainRaw.length : 0}`,
  );
  const ok = totalPending !== null && totalPending > 0 && byState && byDomainValid;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA09AmlQueue(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a09-aml-queue";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/aml/cases?page=1&pageSize=5";
  const response = await ctx.clients.verifier.adminGet("/aml/cases?page=1&pageSize=5");
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; AML cases read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`AML cases list ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const cases = asArray(response.body.cases).filter(isRecord);
  const confidential = cases.filter((entry) => entry.confidential === true).length;
  observed.push(`cases=${cases.length} confidential=${confidential}`);
  const ok = confidential > 0;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA10AmlReports(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a10-aml-reports";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const listTarget = "/api/v1/admin/aml/reports?page=1&pageSize=10";
  const summaryTarget = "/api/v1/admin/aml/reports/summary";
  let ok = true;

  const list = await ctx.clients.verifier.adminGet("/aml/reports?page=1&pageSize=10");
  evidence.push(evidenceRow(`GET ${listTarget}`, listTarget, list, shortHttpSummary(list)));
  let blocked = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, listTarget);
  if (blocked) return blocked;
  if (!list.ok || list.status !== 200 || !isRecord(list.body)) {
    ok = false;
    observed.push(`AML reports list ${shortHttpSummary(list)}`);
  } else {
    const total = numberValue(list.body.total);
    const reports = asArray(list.body.reports);
    observed.push(`reports total=${String(total)} rows=${reports.length}`);
    if (total === null || total <= 0 || !Array.isArray(list.body.reports)) ok = false;
  }

  const summary = await ctx.clients.verifier.adminGet("/aml/reports/summary");
  evidence.push(evidenceRow(`GET ${summaryTarget}`, summaryTarget, summary, shortHttpSummary(summary)));
  blocked = blockedForResponse(summary, checkId, summaryTarget, "admin edge", observed, evidence, ctx, summaryTarget);
  if (blocked) return blocked;
  if (!summary.ok || summary.status !== 200 || !isRecord(summary.body)) {
    ok = false;
    observed.push(`AML reports summary ${shortHttpSummary(summary)}`);
  } else {
    const total = numberValue(summary.body.total);
    const drafts = numberValue(summary.body.drafts);
    observed.push(`summary total=${String(total)} drafts=${String(drafts)}`);
    if (total === null || total <= 0 || drafts === null || drafts <= 0) ok = false;
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, summaryTarget)
    : failed(checkId, observed, evidence, ctx, summaryTarget);
}

export async function verifyAreaA11OperatorCases(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a11-operator-cases";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/operator-cases/summary";
  const response = await ctx.clients.verifier.adminGet("/operator-cases/summary");
  evidence.push(evidenceRow(`GET ${target}`, target, response, shortHttpSummary(response)));
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`operator cases summary ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const summary = isRecord(response.body.summary) ? response.body.summary : null;
  const total = summary ? numberValue(summary.total) : null;
  const open = summary ? numberValue(summary.open) : null;
  const byState = summary ? isRecord(summary.byState) : false;
  observed.push(
    `summary.total=${String(total)}`,
    `summary.open=${String(open)}`,
    `summary.byState present=${String(byState)}`,
  );
  const ok = total !== null && total > 0 && open !== null && byState;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA12FakeRails(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a12-fake-rails";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const overviewTarget = "/api/v1/admin/sandbox/overview";
  const scenariosTarget = "/api/v1/admin/sandbox/fake-rails/scenarios";
  let ok = true;

  const overview = await ctx.clients.verifier.adminGet("/sandbox/overview");
  evidence.push(evidenceRow(`GET ${overviewTarget}`, overviewTarget, overview, shortHttpSummary(overview)));
  let blocked = blockedForResponse(overview, checkId, overviewTarget, "admin edge", observed, evidence, ctx, overviewTarget);
  if (blocked) return blocked;
  if (!overview.ok || overview.status !== 200 || !isRecord(overview.body)) {
    ok = false;
    observed.push(`sandbox overview ${shortHttpSummary(overview)}`);
  } else {
    const plane = nonEmptyString(overview.body.plane);
    const reference = isRecord(overview.body.reference) ? overview.body.reference : null;
    const ready = reference ? reference.ready === true : false;
    const rails = reference ? numberValue(reference.rails) : null;
    observed.push(
      `plane=${plane ?? "missing"}`,
      `reference.ready=${String(ready)}`,
      `reference.rails=${String(rails)}`,
    );
    if (plane !== "SANDBOX" || !ready || rails !== 20) ok = false;
  }

  const scenarios = await ctx.clients.verifier.adminGet("/sandbox/fake-rails/scenarios");
  evidence.push(evidenceRow(`GET ${scenariosTarget}`, scenariosTarget, scenarios, shortHttpSummary(scenarios)));
  blocked = blockedForResponse(scenarios, checkId, scenariosTarget, "admin edge", observed, evidence, ctx, scenariosTarget);
  if (blocked) return blocked;
  if (!scenarios.ok || scenarios.status !== 200 || !isRecord(scenarios.body)) {
    ok = false;
    observed.push(`scenarios ${shortHttpSummary(scenarios)}`);
  } else {
    const rows = asArray(scenarios.body.scenarios);
    observed.push(`scenarios length=${rows.length}`);
    const expected = Object.entries(EMULATED_PROVIDERS);
    const missing = expected.filter(([gateway, rail]) =>
      !rows.some(row => isRecord(row) && row.gatewayCode === gateway && row.railCode === rail)
    );
    observed.push(`matched provider pairs=${expected.length - missing.length}/${expected.length}`);
    if (missing.length) observed.push(`missing or mismatched gateways=${missing.map(([code]) => code).join(", ")}`);
    if (rows.length !== expected.length || missing.length) ok = false;
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, scenariosTarget)
    : failed(checkId, observed, evidence, ctx, scenariosTarget);
}

export async function verifyAreaA14PlatformSettings(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a14-platform-settings";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const targets = [
    "/api/v1/admin/settings",
    "/api/v1/admin/config/v1/definitions",
    "/api/v1/admin/feature-flags",
    "/api/v1/admin/workers/v1",
  ];
  const paths = ["/settings", "/config/v1/definitions", "/feature-flags", "/workers/v1"];
  let ok = true;
  for (let index = 0; index < paths.length; index += 1) {
    const path = paths[index] ?? "";
    const target = targets[index] ?? "";
    const response = await ctx.clients.verifier.adminGet(path);
    evidence.push(evidenceRow(`GET ${target}`, target, response, shortHttpSummary(response)));
    const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, targets[0] ?? target);
    if (blocked) return blocked;
    const jsonBody = isRecord(response.body) || Array.isArray(response.body);
    if (!response.ok || response.status !== 200 || !jsonBody) {
      ok = false;
      observed.push(`${target} ${shortHttpSummary(response)}`);
      continue;
    }
    if (index === 0) {
      const settings = isRecord(response.body) ? asArray(response.body.settings) : [];
      observed.push(`settings=${settings.length}`);
      if (settings.length === 0) ok = false;
    } else {
      observed.push(`${target} HTTP 200 JSON`);
    }
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, targets[0] ?? "")
    : failed(checkId, observed, evidence, ctx, targets[0] ?? "");
}

export async function verifyAreaA15Users(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a15-users";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const path = "/users?search=uat.operator@pg.dev&page=1&pageSize=5";
  const target = `/api/v1/admin${path}`;
  const response = await ctx.clients.verifier.adminGet(path);
  evidence.push(evidenceRow(`GET ${target}`, target, response, shortHttpSummary(response)));
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`users list ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const users = asArray(response.body.users).filter(isRecord);
  const row = users.find((user) => user.email === "uat.operator@pg.dev") ?? null;
  if (row === null) {
    observed.push("uat.operator@pg.dev not found");
    return failed(checkId, observed, evidence, ctx, target);
  }
  const role = nonEmptyString(row.role);
  const authoritiesOk = operatorAuthoritiesValid(row.effectiveAuthorities);
  const count = Array.isArray(row.effectiveAuthorities) ? row.effectiveAuthorities.length : 0;
  observed.push(
    `email=uat.operator@pg.dev`,
    `role=${role ?? "missing"}`,
    `effectiveAuthorities=${count}`,
    `authority set matches OPERATOR without aml or wildcard=${String(authoritiesOk)}`,
  );
  const ok = role === "OPERATOR" && authoritiesOk;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA16Communication(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a16-communication";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/settings/communication/status";
  const response = await ctx.clients.verifier.adminGet("/settings/communication/status");
  evidence.push(evidenceRow(`GET ${target}`, target, response, shortHttpSummary(response)));
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`communication status ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const status = isRecord(response.body.status) ? response.body.status : null;
  const email = status && isRecord(status.email) ? status.email : null;
  const sms = status && isRecord(status.sms) ? status.sms : null;
  const emailEnabled = email ? email.enabled === true : false;
  const emailConfigured = email ? email.configured === true : false;
  const smsEnabled = sms ? sms.enabled === true : null;
  observed.push(
    `status.email.enabled=${String(emailEnabled)}`,
    `status.email.configured=${String(emailConfigured)}`,
    `status.sms.enabled=${String(smsEnabled)}`,
  );
  const ok = emailEnabled && emailConfigured && smsEnabled === false;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyAreaA17Portals(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a17-portals";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const adminUrl = `${portalBase("admin")}/`;
  const merchantUrl = `${portalBase("merchant")}/`;
  const checkoutUrl = `${portalBase("checkout")}/pay/PLSYNTHV0000519`;
  const fakeRailsUrl = `${portalBase("fakeRails")}/`;
  const portals = [
    { name: "admin", url: adminUrl, selfSigned: false },
    { name: "merchant", url: merchantUrl, selfSigned: false },
    { name: "checkout", url: checkoutUrl, selfSigned: false },
    { name: "fake-rails", url: fakeRailsUrl, selfSigned: fakeRailsUrl.startsWith("https://127.0.0.1:8447") },
  ];
  let ok = true;
  for (const portal of portals) {
    const opts = portal.selfSigned ? { allowLoopbackSelfSigned: true } : undefined;
    const response = await ctx.clients.verifier.publicGet(portal.url, opts);
    evidence.push(
      evidenceRow(
        `GET ${portal.url}`,
        portal.url,
        response,
        response.ok ? `${shortHttpSummary(response)}; ${portal.name} portal HTML read` : shortHttpSummary(response),
      ),
    );
    const blocked = blockedForResponse(response, checkId, portal.url, "portal", observed, evidence, ctx, adminUrl);
    if (blocked) return blocked;
    const html = looksLikeHtml(response.body);
    observed.push(`${portal.name} portal status=${response.status} html=${String(html)}`);
    if (response.status !== 200 || !html) ok = false;
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, adminUrl)
    : failed(checkId, observed, evidence, ctx, adminUrl);
}

export async function verifyAreaA18Guide(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "area-a18-guide";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const guideUrl = `${portalBase("admin")}/guide`;
  const progressTarget = "/api/v1/admin/academy/progress";
  let ok = true;

  const guide = await ctx.clients.verifier.publicGet(guideUrl);
  evidence.push(
    evidenceRow(
      `GET ${guideUrl}`,
      guideUrl,
      guide,
      guide.ok ? `${shortHttpSummary(guide)}; admin guide HTML read` : shortHttpSummary(guide),
    ),
  );
  let blocked = blockedForResponse(guide, checkId, guideUrl, "admin portal", observed, evidence, ctx, guideUrl);
  if (blocked) return blocked;
  const guideHtml = looksLikeHtml(guide.body);
  observed.push(`admin portal /guide status=${guide.status} html=${String(guideHtml)}`);
  if (guide.status !== 200 || !guideHtml) ok = false;

  const progress = await ctx.clients.verifier.adminGet("/academy/progress");
  evidence.push(
    evidenceRow(
      `GET ${progressTarget}`,
      progressTarget,
      progress,
      progress.ok ? `${shortHttpSummary(progress)}; academy progress read` : shortHttpSummary(progress),
    ),
  );
  blocked = blockedForResponse(progress, checkId, progressTarget, "admin edge", observed, evidence, ctx, progressTarget);
  if (blocked) return blocked;
  observed.push(`academy progress status=${progress.status}`);
  if (progress.status !== 200) ok = false;
  observed.push("Guide article/term counts are client-side: NOT VERIFIED by API.");

  return ok
    ? passed(checkId, observed, evidence, ctx, guideUrl)
    : failed(checkId, observed, evidence, ctx, guideUrl);
}
