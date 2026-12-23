import type { VerificationResult } from "./types.ts";
import {
  asArray,
  blockedForResponse,
  evidenceRow,
  failed,
  isRecord,
  moneyEquals,
  nonEmptyString,
  numberValue,
  passed,
  responseCode,
  shortHttpSummary,
  type EvidenceRow,
  type VerifierContext,
} from "./support.ts";

const CANONICAL_CASE_ID = "10be6c18-d37b-747e-8889-000000021565";
const CANONICAL_CASE_REF = "AML-00021565";
const CANONICAL_SUBJECT_REF = "PA-MXVMDH1X-9D1A69552A";
const CANONICAL_MERCHANT_ID = "10be6c18-d37b-747e-8889-0000000000e2";
const CANONICAL_MERCHANT_NAME = "زينب الغرياني للمواد الغذائية - مصراتة";
const CANONICAL_RULE_CODE = "AML-SINGLE-LARGE-SYNTHV1";
const CANONICAL_AMOUNT = "19530.0000";
const CANONICAL_SEVERITY = "HIGH";
const CANONICAL_STATUS = "IN_REVIEW";

const OPEN_CASE_STATUSES = ["OPEN", "IN_REVIEW", "PENDING_CHECKER"];
const REQUIRED_AML_AUTHORITIES = ["COMPLIANCE", "MLRO", "aml:read", "aml:write"];
const MERCHANT_CONFIDENTIAL_KEYS = [
  "caseRef",
  "caseId",
  "triggerReason",
  "reviewerNotes",
  "confidential",
  "severity",
  "evidence",
];

function isCanonicalIdentityRow(row: Record<string, unknown>): boolean {
  return row.id === CANONICAL_CASE_ID && row.caseRef === CANONICAL_CASE_REF;
}

function findCanonical(rows: unknown[]): Record<string, unknown> | null {
  for (const row of rows) {
    if (isRecord(row) && isCanonicalIdentityRow(row)) return row;
  }
  return null;
}

function leakedMerchantKeys(row: Record<string, unknown>): string[] {
  return MERCHANT_CONFIDENTIAL_KEYS.filter((key) =>
    Object.prototype.hasOwnProperty.call(row, key),
  );
}

interface LookupOutcome {
  row: Record<string, unknown> | null;
  searchRows: number;
  blocked: VerificationResult | null;
}

async function findCanonicalInSearch(
  checkId: string,
  ctx: VerifierContext,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<LookupOutcome> {
  const pageSize = 50;
  let page = 1;
  let searchRows = 0;
  while (page <= 1000) {
    const path = `/aml/cases?search=${encodeURIComponent(CANONICAL_CASE_REF)}&page=${page}&pageSize=${pageSize}`;
    const target = `/api/v1/admin${path}`;
    const response = await ctx.clients.verifier.adminGet(path);
    evidence.push(
      evidenceRow(
        `GET ${target}`,
        target,
        response,
        response.ok ? `${shortHttpSummary(response)}; AML case search read` : shortHttpSummary(response),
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
      defaultTarget,
    );
    if (blocked) return { row: null, searchRows, blocked };
    if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
      observed.push(`AML search ${shortHttpSummary(response)}`);
      return { row: null, searchRows, blocked: null };
    }
    const cases = asArray(response.body.cases);
    searchRows += cases.length;
    const row = findCanonical(cases);
    if (row) return { row, searchRows, blocked: null };
    const total = numberValue(response.body.total);
    if (cases.length === 0) break;
    if (total !== null && page * pageSize >= total) break;
    if (total === null && cases.length < pageSize) break;
    page += 1;
  }
  observed.push(`case-ref search rows=${searchRows}`);
  return { row: null, searchRows, blocked: null };
}

async function findCanonicalInUnfiltered(
  checkId: string,
  ctx: VerifierContext,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<LookupOutcome> {
  const pageSize = 200;
  let page = 1;
  let rowsSeen = 0;
  while (page <= 1000) {
    const path = `/aml/cases?page=${page}&pageSize=${pageSize}`;
    const target = `/api/v1/admin${path}`;
    const response = await ctx.clients.verifier.adminGet(path);
    evidence.push(
      evidenceRow(
        `GET ${target}`,
        target,
        response,
        response.ok ? `${shortHttpSummary(response)}; AML case page read` : shortHttpSummary(response),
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
      defaultTarget,
    );
    if (blocked) return { row: null, searchRows: rowsSeen, blocked };
    if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
      observed.push(`AML unfiltered page ${page} ${shortHttpSummary(response)}`);
      return { row: null, searchRows: rowsSeen, blocked: null };
    }
    const cases = asArray(response.body.cases);
    rowsSeen += cases.length;
    const row = findCanonical(cases);
    if (row) return { row, searchRows: rowsSeen, blocked: null };
    const total = numberValue(response.body.total);
    if (cases.length === 0) break;
    if (total !== null && page * pageSize >= total) break;
    if (total === null && cases.length < pageSize) break;
    page += 1;
  }
  observed.push(`unfiltered list rows=${rowsSeen}`);
  return { row: null, searchRows: rowsSeen, blocked: null };
}

async function unfilteredContainsCanonical(
  checkId: string,
  ctx: VerifierContext,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<{ found: boolean; blocked: VerificationResult | null }> {
  const firstPath = "/aml/cases?page=1&pageSize=50";
  const firstTarget = `/api/v1/admin${firstPath}`;
  const first = await ctx.clients.verifier.adminGet(firstPath);
  evidence.push(
    evidenceRow(
      `GET ${firstTarget}`,
      firstTarget,
      first,
      first.ok ? `${shortHttpSummary(first)}; AML unfiltered list read` : shortHttpSummary(first),
    ),
  );
  let blocked = blockedForResponse(first, checkId, firstTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return { found: false, blocked };
  if (!first.ok || first.status !== 200 || !isRecord(first.body)) {
    observed.push(`unfiltered list ${shortHttpSummary(first)}`);
    return { found: false, blocked: null };
  }
  if (findCanonical(asArray(first.body.cases))) return { found: true, blocked: null };
  const scan = await findCanonicalInUnfiltered(checkId, ctx, observed, evidence, defaultTarget);
  if (scan.blocked) return { found: false, blocked: scan.blocked };
  return { found: scan.row !== null, blocked: null };
}

export async function verifyCaseBLookup(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-b-lookup";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const defaultTarget = "/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50";

  const search = await findCanonicalInSearch(checkId, ctx, observed, evidence, defaultTarget);
  if (search.blocked) return search.blocked;
  let row = search.row;
  let viaSearch = row !== null;
  if (row === null) {
    const unfiltered = await findCanonicalInUnfiltered(checkId, ctx, observed, evidence, defaultTarget);
    if (unfiltered.blocked) return unfiltered.blocked;
    row = unfiltered.row;
    viaSearch = false;
  }
  if (row === null) {
    observed.push("No seeded confidential open AML case AML-00021565 was found.");
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }

  const status = nonEmptyString(row.status);
  const severity = row.severity;
  const ruleCode = row.ruleCode;
  const amount = row.amount;
  const merchantName = nonEmptyString(row.merchantName);
  const subjectType = nonEmptyString(row.subjectType);
  const subjectId = nonEmptyString(row.subjectId);
  const subjectReference = nonEmptyString(row.subjectReference);
  const confidential = row.confidential === true;
  const statusOpen = status !== null && OPEN_CASE_STATUSES.includes(status);
  observed.push(
    `caseRef=${String(row.caseRef)}`,
    `status=${status ?? "missing"}`,
    `severity=${String(severity)}`,
    `ruleCode=${String(ruleCode)}`,
    `amount=${String(amount)}`,
    `confidential=${String(confidential)}`,
    `merchantName=${merchantName ?? "missing"}`,
    `lookupPath=${viaSearch ? "case-ref search" : "full page scan"}`,
  );
  const ok =
    confidential &&
    statusOpen &&
    subjectType === "PAYMENT_ATTEMPT" &&
    subjectId !== null &&
    subjectReference !== null &&
    merchantName === CANONICAL_MERCHANT_NAME;
  if (!ok) {
    observed.push(
      `subjectType=${subjectType ?? "missing"}`,
      `subjectId=${subjectId ? "present" : "missing"}`,
      `subjectReference=${subjectReference ? "present" : "missing"}`,
      `confidentialOpen=${String(confidential && statusOpen)}`,
    );
  }
  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseBReviewerList(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-b-reviewer-list";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const defaultTarget = "/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50";

  const search = await findCanonicalInSearch(checkId, ctx, observed, evidence, defaultTarget);
  if (search.blocked) return search.blocked;
  if (search.row === null) {
    observed.push("case-ref search returned no row for AML-00021565");
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }
  const row = search.row;
  const status = nonEmptyString(row.status);
  const severity = nonEmptyString(row.severity);
  const ruleCode = nonEmptyString(row.ruleCode);
  const merchantName = nonEmptyString(row.merchantName);
  const amountOk = moneyEquals(row.amount, CANONICAL_AMOUNT);
  const listCheck = await unfilteredContainsCanonical(
    checkId,
    ctx,
    observed,
    evidence,
    defaultTarget,
  );
  if (listCheck.blocked) return listCheck.blocked;
  const ok =
    row.caseRef === CANONICAL_CASE_REF &&
    merchantName === CANONICAL_MERCHANT_NAME &&
    row.confidential === true &&
    status === CANONICAL_STATUS &&
    severity === CANONICAL_SEVERITY &&
    ruleCode === CANONICAL_RULE_CODE &&
    amountOk &&
    listCheck.found;
  observed.push(
    `caseRef=${String(row.caseRef)}`,
    `confidential=${String(row.confidential === true)}`,
    `status=${status ?? "missing"}`,
    `severity=${severity ?? "missing"}`,
    `ruleCode=${ruleCode ?? "missing"}`,
    `amount=${String(row.amount)}`,
    `merchantName=${merchantName ?? "missing"}`,
    `searchByCaseRef=found`,
    `unfilteredListContains=${String(listCheck.found)}`,
  );
  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseBReviewerDetail(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-b-reviewer-detail";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const caseId = nonEmptyString(params.caseId) ?? CANONICAL_CASE_ID;
  const target = `/api/v1/admin/aml/cases/${encodeURIComponent(caseId)}`;
  const response = await ctx.clients.verifier.adminGet(`/aml/cases/${encodeURIComponent(caseId)}`);
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; AML case detail read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  const caseObj = isRecord(response.body) && isRecord(response.body.case) ? response.body.case : null;
  if (!response.ok || response.status !== 200 || caseObj === null) {
    observed.push(`detail ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const hasTriggerReason = Object.prototype.hasOwnProperty.call(caseObj, "triggerReason");
  const hasReviewerNotes = Object.prototype.hasOwnProperty.call(caseObj, "reviewerNotes");
  const merchantName = nonEmptyString(caseObj.merchantName);
  const confidentiality = caseObj.confidential === true;
  const status = nonEmptyString(caseObj.status);
  const holdValue = caseObj.holdJournalEntry;
  const holdPresent = holdValue !== null && holdValue !== undefined;
  observed.push(
    `caseRef=${String(caseObj.caseRef)}`,
    `confidential=${String(confidentiality)}`,
    `status=${status ?? "missing"}`,
    `severity=${String(caseObj.severity)}`,
    `ruleCode=${String(caseObj.ruleCode)}`,
    `amount=${String(caseObj.amount)}`,
    `merchantName=${merchantName ?? "missing"}`,
    hasTriggerReason
      ? "triggerReason key present (value not shown)"
      : "triggerReason key missing",
    hasReviewerNotes
      ? "reviewerNotes key present (value not shown)"
      : "reviewerNotes key missing",
    `holdJournalEntry=${holdPresent ? "present" : "null"}`,
  );
  const ok =
    caseObj.id === caseId &&
    caseObj.caseRef === CANONICAL_CASE_REF &&
    confidentiality &&
    status === CANONICAL_STATUS &&
    merchantName === CANONICAL_MERCHANT_NAME &&
    hasTriggerReason &&
    hasReviewerNotes;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

export async function verifyCaseBOperatorDenied(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-b-operator-denied";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const caseId = nonEmptyString(params.caseId) ?? CANONICAL_CASE_ID;
  const defaultTarget = `/api/v1/admin/aml/cases/${encodeURIComponent(caseId)}`;
  const amlPaths = [
    `/aml/cases/${encodeURIComponent(caseId)}`,
    "/aml/cases?page=1&pageSize=5",
    "/aml/rules?page=1&pageSize=5",
  ];
  let ok = true;

  for (const path of amlPaths) {
    const target = `/api/v1/admin${path}`;
    const response = await ctx.clients.operator.operatorGet(path);
    evidence.push(
      evidenceRow(
        `GET ${target}`,
        target,
        response,
        response.ok ? `${shortHttpSummary(response)}; operator AML probe` : shortHttpSummary(response),
      ),
    );
    const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, defaultTarget);
    if (blocked) return blocked;
    const code = responseCode(response);
    const body = isRecord(response.body) ? response.body : null;
    const details = body && isRecord(body.details) ? body.details : null;
    const requiredRaw = details ? details.required : null;
    const required = asArray(requiredRaw).filter((value): value is string => typeof value === "string");
    const hasRequired = REQUIRED_AML_AUTHORITIES.every((entry) => required.includes(entry));
    const callOk = response.status === 403 && code === "EDGE_AUTHORITY_DENIED" && hasRequired;
    observed.push(
      `${target} status=${response.status} code=${code} required=${required.join("/") || "missing"}`,
    );
    if (!callOk) ok = false;
  }

  const operatorCasePath = `/operator-cases/${encodeURIComponent(caseId)}`;
  const operatorCaseTarget = `/api/v1/admin${operatorCasePath}`;
  const operatorCase = await ctx.clients.operator.operatorGet(operatorCasePath);
  evidence.push(
    evidenceRow(
      `GET ${operatorCaseTarget}`,
      operatorCaseTarget,
      operatorCase,
      operatorCase.ok ? `${shortHttpSummary(operatorCase)}; operator-case probe` : shortHttpSummary(operatorCase),
    ),
  );
  const blocked = blockedForResponse(
    operatorCase,
    checkId,
    operatorCaseTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    defaultTarget,
  );
  if (blocked) return blocked;
  const operatorCaseCode = responseCode(operatorCase);
  const operatorCaseOk = operatorCase.status === 404 && operatorCaseCode === "OPERATOR_CASE_NOT_FOUND";
  observed.push(
    `operator-cases status=${operatorCase.status} code=${operatorCaseCode}`,
  );
  if (!operatorCaseOk) ok = false;

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

interface PaymentsRowOutcome {
  row: Record<string, unknown> | null;
  blocked: VerificationResult | null;
}

async function fetchMerchantPaymentsRow(
  checkId: string,
  ctx: VerifierContext,
  reference: string,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<PaymentsRowOutcome> {
  const path = "/payments?page=1&pageSize=200";
  const target = `/api/v1/merchant${path}`;
  const response = await ctx.clients.caseBOwner.merchantGet(path);
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; merchant payments read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(
    response,
    checkId,
    "/api/v1/merchant/payments",
    "merchant edge",
    observed,
    evidence,
    ctx,
    defaultTarget,
  );
  if (blocked) return { row: null, blocked };
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`merchant payments ${shortHttpSummary(response)}`);
    return { row: null, blocked: null };
  }
  const payments = asArray(response.body.payments);
  for (const payment of payments) {
    if (isRecord(payment) && payment.reference === reference) {
      return { row: payment, blocked: null };
    }
  }
  observed.push(`merchant payments row for reference=${reference} missing`);
  return { row: null, blocked: null };
}

interface CrossEdgeOutcome {
  adminOk: boolean;
  merchantOk: boolean;
  blocked: VerificationResult | null;
}

async function checkCrossEdgeDenied(
  checkId: string,
  ctx: VerifierContext,
  caseId: string,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<CrossEdgeOutcome> {
  const path = `/api/v1/admin/aml/cases/${encodeURIComponent(caseId)}`;
  const admin = await ctx.clients.caseBOwner.edgeGet("admin", path);
  evidence.push(
    evidenceRow(
      `GET admin-edge ${path} with merchant token`,
      path,
      admin,
      admin.ok ? `${shortHttpSummary(admin)}; admin-edge probe` : shortHttpSummary(admin),
    ),
  );
  let blocked = blockedForResponse(
    admin,
    checkId,
    path,
    "admin edge",
    observed,
    evidence,
    ctx,
    defaultTarget,
    false,
  );
  if (blocked) return { adminOk: false, merchantOk: false, blocked };
  const adminCode = responseCode(admin);
  const adminOk = admin.status === 401 && adminCode === "AUTH_INVALID";
  observed.push(`admin-edge admin AML call status=${admin.status} code=${adminCode}`);

  const merchant = await ctx.clients.caseBOwner.edgeGet("merchant", path);
  evidence.push(
    evidenceRow(
      `GET merchant-edge ${path} with merchant token`,
      path,
      merchant,
      merchant.ok ? `${shortHttpSummary(merchant)}; merchant-edge probe` : shortHttpSummary(merchant),
    ),
  );
  blocked = blockedForResponse(
    merchant,
    checkId,
    path,
    "merchant edge",
    observed,
    evidence,
    ctx,
    defaultTarget,
    false,
  );
  if (blocked) return { adminOk, merchantOk: false, blocked };
  const merchantCode = responseCode(merchant);
  const merchantOk = merchant.status === 404 && merchantCode === "NOT_FOUND";
  observed.push(`merchant-edge admin path status=${merchant.status} code=${merchantCode}`);
  return { adminOk, merchantOk, blocked: null };
}

async function resolveReferenceForMerchantRow(
  checkId: string,
  ctx: VerifierContext,
  params: Record<string, string>,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<{ reference: string; blocked: VerificationResult | null }> {
  const explicit = nonEmptyString(params.reference);
  if (explicit) return { reference: explicit, blocked: null };
  const caseId = nonEmptyString(params.caseId);
  if (!caseId) return { reference: CANONICAL_SUBJECT_REF, blocked: null };
  const target = `/api/v1/admin/aml/cases/${encodeURIComponent(caseId)}`;
  const response = await ctx.clients.verifier.adminGet(`/aml/cases/${encodeURIComponent(caseId)}`);
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; subject reference read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return { reference: CANONICAL_SUBJECT_REF, blocked };
  if (response.ok && response.status === 200 && isRecord(response.body) && isRecord(response.body.case)) {
    const subjectReference = nonEmptyString(response.body.case.subjectReference);
    if (subjectReference) {
      observed.push("subject reference read from case detail");
      return { reference: subjectReference, blocked: null };
    }
  }
  observed.push("case detail subject reference unavailable; using canonical reference");
  return { reference: CANONICAL_SUBJECT_REF, blocked: null };
}

export async function verifyCaseBMerchantRow(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-b-merchant-row";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const caseId = nonEmptyString(params.caseId) ?? CANONICAL_CASE_ID;
  const defaultTarget = "/api/v1/merchant/payments?page=1&pageSize=200";
  let ok = true;

  const referenceOutcome = await resolveReferenceForMerchantRow(
    checkId,
    ctx,
    params,
    observed,
    evidence,
    defaultTarget,
  );
  if (referenceOutcome.blocked) return referenceOutcome.blocked;
  const reference = referenceOutcome.reference;

  const paymentOutcome = await fetchMerchantPaymentsRow(
    checkId,
    ctx,
    reference,
    observed,
    evidence,
    defaultTarget,
  );
  if (paymentOutcome.blocked) return paymentOutcome.blocked;
  const row = paymentOutcome.row;
  if (row === null) {
    ok = false;
  } else {
    const status = nonEmptyString(row.status);
    const substatus = nonEmptyString(row.substatus);
    const leaked = leakedMerchantKeys(row);
    const merchantOk = row.merchantId === CANONICAL_MERCHANT_ID;
    const customerLabelPresent = nonEmptyString(row.customerLabel) !== null;
    observed.push(
      `merchant payments row reference=${String(row.reference)}`,
      `status=${status ?? "missing"}`,
      `substatus=${substatus ?? "missing"}`,
      `merchantId matches canonical=${String(merchantOk)}`,
      `customerLabel present=${String(customerLabelPresent)}`,
      `confidential keys leaked=${String(leaked.length)}`,
    );
    if (status !== "CREATED" || substatus !== "AML_HOLD" || leaked.length > 0 || !merchantOk) {
      ok = false;
    }
  }

  const cross = await checkCrossEdgeDenied(checkId, ctx, caseId, observed, evidence, defaultTarget);
  if (cross.blocked) return cross.blocked;
  if (!cross.adminOk || !cross.merchantOk) ok = false;

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyCaseBSameRecord(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "case-b-same-record";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const caseId = nonEmptyString(params.caseId) ?? CANONICAL_CASE_ID;
  const detailTarget = `/api/v1/admin/aml/cases/${encodeURIComponent(caseId)}`;
  const defaultTarget = detailTarget;
  let ok = true;

  const detail = await ctx.clients.verifier.adminGet(`/aml/cases/${encodeURIComponent(caseId)}`);
  evidence.push(
    evidenceRow(
      `GET ${detailTarget}`,
      detailTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; AML case detail read` : shortHttpSummary(detail),
    ),
  );
  let blocked = blockedForResponse(detail, checkId, detailTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  const caseObj = isRecord(detail.body) && isRecord(detail.body.case) ? detail.body.case : null;
  if (!detail.ok || detail.status !== 200 || caseObj === null) {
    observed.push(`detail ${shortHttpSummary(detail)}`);
    ok = false;
  } else {
    const hasTriggerReason = Object.prototype.hasOwnProperty.call(caseObj, "triggerReason");
    const hasReviewerNotes = Object.prototype.hasOwnProperty.call(caseObj, "reviewerNotes");
    const merchantName = nonEmptyString(caseObj.merchantName);
    const status = nonEmptyString(caseObj.status);
    const subjectReference = nonEmptyString(caseObj.subjectReference);
    const confidentiality = caseObj.confidential === true;
    observed.push(
      `caseRef=${String(caseObj.caseRef)}`,
      `confidential=${String(confidentiality)}`,
      `status=${status ?? "missing"}`,
      `severity=${String(caseObj.severity)}`,
      `ruleCode=${String(caseObj.ruleCode)}`,
      `amount=${String(caseObj.amount)}`,
      `merchantName=${merchantName ?? "missing"}`,
      `subjectReferenceMatches=${String(subjectReference === CANONICAL_SUBJECT_REF)}`,
      hasTriggerReason
        ? "triggerReason key present (value not shown)"
        : "triggerReason key missing",
      hasReviewerNotes
        ? "reviewerNotes key present (value not shown)"
        : "reviewerNotes key missing",
    );
    if (
      caseObj.id !== caseId ||
      caseObj.caseRef !== CANONICAL_CASE_REF ||
      !confidentiality ||
      status !== CANONICAL_STATUS ||
      merchantName !== CANONICAL_MERCHANT_NAME ||
      subjectReference !== CANONICAL_SUBJECT_REF ||
      !hasTriggerReason ||
      !hasReviewerNotes
    ) {
      ok = false;
    }
  }

  const paymentOutcome = await fetchMerchantPaymentsRow(
    checkId,
    ctx,
    CANONICAL_SUBJECT_REF,
    observed,
    evidence,
    defaultTarget,
  );
  if (paymentOutcome.blocked) return paymentOutcome.blocked;
  const row = paymentOutcome.row;
  if (row === null) {
    ok = false;
  } else {
    const status = nonEmptyString(row.status);
    const substatus = nonEmptyString(row.substatus);
    const leaked = leakedMerchantKeys(row);
    const merchantOk = row.merchantId === CANONICAL_MERCHANT_ID;
    observed.push(
      `merchant row reference=${String(row.reference)}`,
      `merchant row status=${status ?? "missing"}`,
      `merchant row substatus=${substatus ?? "missing"}`,
      `merchant row merchantId matches canonical=${String(merchantOk)}`,
      `merchant row confidential keys leaked=${String(leaked.length)}`,
    );
    if (row.reference !== CANONICAL_SUBJECT_REF || status !== "CREATED" || substatus !== "AML_HOLD" || leaked.length > 0 || !merchantOk) {
      ok = false;
    }
  }

  const cross = await checkCrossEdgeDenied(checkId, ctx, caseId, observed, evidence, defaultTarget);
  if (cross.blocked) return cross.blocked;
  if (!cross.adminOk || !cross.merchantOk) ok = false;

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}
