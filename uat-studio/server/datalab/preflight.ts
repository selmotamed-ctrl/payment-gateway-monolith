import { randomUUID } from "node:crypto";
import { apiBase, hostPortOf, identityEmail, readSecret } from "../credentials.ts";
import { HttpError } from "../http.ts";
import { createReadOnlyClients, ProductClient, type ProductResponse } from "../product-client.ts";
import { redactString } from "../redact.ts";
import { getAction } from "./catalog.ts";

export const CANONICAL_CASE_ID = "10be6c18-d37b-747e-8889-000000021565";
export const CANONICAL_CASE_REF = "AML-00021565";
export const CANONICAL_CASE_MERCHANT_ID = "10be6c18-d37b-747e-8889-0000000000e2";
export const CANONICAL_CASE_MERCHANT_NAME = "زينب الغرياني للمواد الغذائية - مصراتة";
export const CANONICAL_CASE_MERCHANT_EMAIL = "zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly";

export const OPERATOR_AUTHORITIES: readonly string[] = [
  "attempt:read",
  "attempt:inquire",
  "case:read",
  "case:write",
  "merchant:read",
  "kyb:read",
  "kyb:write",
  "report_engine:run",
];

export interface PreflightCheck {
  code: string;
  label: string;
  ok: boolean;
  detail: string;
}

export interface PreflightResult {
  actionId: string;
  ok: boolean;
  checks: PreflightCheck[];
  checkedAt: string;
}

export interface EvidenceRow {
  label: string;
  target: string;
  httpStatus: number | null;
  summary: string;
}

export interface CanonicalCaseRow {
  id: string;
  caseRef: string;
  status?: unknown;
  severity?: unknown;
  confidential?: unknown;
  subjectType?: unknown;
  subjectId?: unknown;
  subjectReference?: unknown;
  merchantName?: unknown;
  [key: string]: unknown;
}

export interface CanonicalCaseLookupFound {
  status: "found";
  row: CanonicalCaseRow;
  subjectReference: string;
  evidence: EvidenceRow[];
}

export interface CanonicalCaseLookupAbsent {
  status: "absent";
  evidence: EvidenceRow[];
}

export interface CanonicalCaseLookupUpstream {
  status: "upstream";
  response: ProductResponse;
  evidence: EvidenceRow[];
}

export type CanonicalCaseLookup =
  | CanonicalCaseLookupFound
  | CanonicalCaseLookupAbsent
  | CanonicalCaseLookupUpstream;

interface CachedPreflight {
  bootId: string;
  ok: boolean;
  at: number;
}

const PREFLIGHT_TTL_MS = 10 * 60 * 1000;
const PREFLIGHT_BOOT_ID = randomUUID();
const preflightCache = new Map<string, Map<string, CachedPreflight>>();

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function httpStatusOf(response: ProductResponse): number | null {
  return response.status > 0 ? response.status : null;
}

function evidenceFor(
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

function upstreamSummary(response: ProductResponse): string {
  const code = response.code && response.code.length > 0 ? response.code : `HTTP_${response.status}`;
  const message = redactString(response.message ?? "request failed").slice(0, 180);
  return `HTTP ${response.status} ${code}: ${message}`;
}

export function missingCredentialDetail(key: string): string {
  return `Missing server credential: ${key} (systemd LoadCredential ${key.toLowerCase()}). Ask the operator to redeploy the UAT service with the credential.`;
}

function loginFailureDetail(
  email: string,
  plane: "admin" | "merchant",
  response: ProductResponse,
): string {
  const edgeLabel = plane === "admin" ? "Admin" : "Merchant";
  const hostPort = hostPortOf(apiBase(plane));
  const code = response.code && response.code.length > 0 ? response.code : `HTTP_${response.status}`;
  return `${edgeLabel} login failed for ${email} (HTTP ${response.status} ${code}). Check the credential value and that the ${edgeLabel} edge is reachable on ${hostPort}.`;
}

function missingAccountDetail(email: string): string {
  return `Check failed — missing account: ${email}. Ask the operator to run core-rs admin seed-uat.`;
}

function wrongPlaneDetail(): string {
  return "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.";
}

function fakeRailsDetail(reason: string): string {
  return `The Sandbox overview reports fakeRails.ok=false: ${reason}. Check pg-fake-rails-back service.`;
}

function apiContractDetail(reason: string): string {
  return `The Sandbox scenarios API check failed: ${reason}. Check the Sandbox control endpoints and press Preflight again.`;
}

function httpReason(response: ProductResponse): string {
  const code = response.code && response.code.length > 0 ? response.code : `HTTP_${response.status}`;
  return `HTTP ${response.status} ${code}`;
}

function check(
  code: string,
  label: string,
  ok: boolean,
  detail: string,
): PreflightCheck {
  return { code, label, ok, detail: redactString(detail) };
}

function casesFromBody(body: unknown): CanonicalCaseRow[] {
  if (!isRecord(body) || !Array.isArray(body.cases)) return [];
  return body.cases.filter((entry): entry is CanonicalCaseRow => isRecord(entry));
}

function isCanonicalBaseRow(entry: CanonicalCaseRow): boolean {
  return (
    entry.id === CANONICAL_CASE_ID &&
    entry.caseRef === CANONICAL_CASE_REF &&
    entry.confidential === true &&
    entry.merchantName === CANONICAL_CASE_MERCHANT_NAME
  );
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isFullCanonicalRow(entry: CanonicalCaseRow): boolean {
  if (!isCanonicalBaseRow(entry)) return false;
  if (
    entry.status !== "OPEN" &&
    entry.status !== "IN_REVIEW" &&
    entry.status !== "PENDING_CHECKER"
  ) {
    return false;
  }
  if (entry.subjectType !== "PAYMENT_ATTEMPT") return false;
  if (!isNonEmptyString(entry.subjectId)) return false;
  const reference = entry.subjectReference;
  if (isNonEmptyString(reference) && !/^PA-/.test(reference)) return false;
  return true;
}

/**
 * Deterministic canonical Case B lookup: try the case-ref search first, then paginate every
 * unfiltered page at pageSize=200 if the row is not in the search response. Never return an
 * arbitrary confidential row.
 */
export async function lookupCanonicalCase(
  client: ProductClient,
  full: boolean,
): Promise<CanonicalCaseLookup> {
  const evidence: EvidenceRow[] = [];
  const searchPath = `/aml/cases?search=${encodeURIComponent(CANONICAL_CASE_REF)}&page=1&pageSize=50`;
  const first = await client.adminGet(searchPath);
  evidence.push(
    evidenceFor(
      "GET /api/v1/admin/aml/cases search",
      `/api/v1/admin${searchPath}`,
      first,
      first.ok
        ? `HTTP ${first.status}; ${casesFromBody(first.body).length} case row(s) returned`
        : upstreamSummary(first),
    ),
  );
  if (!first.ok || first.status !== 200) {
    return { status: "upstream", response: first, evidence };
  }

  const matcher = full ? isFullCanonicalRow : isCanonicalBaseRow;
  let match: CanonicalCaseRow | null = null;
  for (const row of casesFromBody(first.body)) {
    if (matcher(row)) {
      match = row;
      break;
    }
  }

  if (match === null) {
    let page = 1;
    while (page <= 1000) {
      const pagePath = `/aml/cases?page=${page}&pageSize=200`;
      const response = await client.adminGet(pagePath);
      evidence.push(
        evidenceFor(
          `GET /api/v1/admin/aml/cases page ${page}`,
          `/api/v1/admin${pagePath}`,
          response,
          response.ok
            ? `HTTP ${response.status}; ${casesFromBody(response.body).length} case row(s) returned`
            : upstreamSummary(response),
        ),
      );
      if (!response.ok || response.status !== 200) {
        return { status: "upstream", response, evidence };
      }
      const cases = casesFromBody(response.body);
      for (const row of cases) {
        if (matcher(row)) {
          match = row;
          break;
        }
      }
      if (match !== null) break;
      const totalRaw = isRecord(response.body) ? response.body.total : undefined;
      const total = typeof totalRaw === "number" ? totalRaw : Number(totalRaw);
      if (cases.length === 0) break;
      if (Number.isFinite(total) && page * 200 >= total) break;
      if (!Number.isFinite(total) && cases.length < 200) break;
      page += 1;
    }
  }

  if (match === null) return { status: "absent", evidence };

  if (!full) {
    const ref = isNonEmptyString(match.subjectReference) ? match.subjectReference : "";
    return { status: "found", row: match, subjectReference: ref, evidence };
  }

  let subjectReference = isNonEmptyString(match.subjectReference) ? match.subjectReference : "";
  if (subjectReference.length === 0) {
    const detailPath = `/aml/cases/${encodeURIComponent(CANONICAL_CASE_ID)}`;
    const detail = await client.adminGet(detailPath);
    evidence.push(
      evidenceFor(
        "GET /api/v1/admin/aml/cases detail",
        `/api/v1/admin${detailPath}`,
        detail,
        detail.ok ? `HTTP ${detail.status}; canonical case detail returned` : upstreamSummary(detail),
      ),
    );
    if (!detail.ok || detail.status !== 200) {
      return { status: "upstream", response: detail, evidence };
    }
    const detailCase = isRecord(detail.body) && isRecord(detail.body.case) ? detail.body.case : null;
    const detailReference = detailCase ? detailCase.subjectReference : undefined;
    if (!isNonEmptyString(detailReference) || !/^PA-/.test(detailReference)) {
      return { status: "absent", evidence };
    }
    subjectReference = detailReference;
  }
  if (!/^PA-/.test(subjectReference)) return { status: "absent", evidence };
  return { status: "found", row: match, subjectReference, evidence };
}

export function operatorAuthoritiesValid(authorities: unknown): boolean {
  if (!Array.isArray(authorities) || authorities.length !== OPERATOR_AUTHORITIES.length) {
    return false;
  }
  const values = authorities.filter((entry): entry is string => typeof entry === "string");
  if (values.length !== OPERATOR_AUTHORITIES.length) return false;
  if (
    values.some(
      (entry) => entry.startsWith("aml:") || entry === "aml.read_confidential" || entry === "*",
    )
  ) {
    return false;
  }
  const sortedValues = [...values].sort();
  const sortedExpected = [...OPERATOR_AUTHORITIES].sort();
  return sortedValues.every((entry, index) => entry === sortedExpected[index]);
}

async function computePreparePreflight(actionId: string): Promise<PreflightResult> {
  const checks: PreflightCheck[] = [];
  const passwordKey = "UAT_DATA_LAB_PASSWORD";
  const credentialOk = readSecret(passwordKey) !== null;
  const missing = missingCredentialDetail(passwordKey);
  const datalab = new ProductClient({ identity: "datalab" });

  checks.push(
    check(
      "CREDENTIALS_PRESENT",
      "Data Lab service credential is present on this server",
      credentialOk,
      credentialOk ? "Credential present." : missing,
    ),
  );

  let loginOk = false;
  let loginDetail = missing;
  if (credentialOk) {
    const email = identityEmail("datalab");
    const me = await datalab.adminGet("/auth/me");
    loginOk = me.ok && me.status === 200;
    loginDetail = loginOk
      ? "Data Lab admin session authenticated."
      : loginFailureDetail(email, "admin", me);
  }
  checks.push(
    check(
      "ADMIN_LOGIN",
      "Data Lab admin session signs in at the Admin edge",
      loginOk,
      loginDetail,
    ),
  );

  let overview: ProductResponse | null = null;
  let overviewBody: Record<string, unknown> | null = null;
  if (credentialOk && loginOk) {
    overview = await datalab.adminGet("/sandbox/overview");
    overviewBody = overview.ok && overview.status === 200 && isRecord(overview.body)
      ? overview.body
      : null;
  }
  const planeOk = overviewBody !== null && overviewBody.plane === "SANDBOX";
  checks.push(
    check(
      "SANDBOX_PLANE",
      "Sandbox core reports plane SANDBOX",
      planeOk,
      planeOk ? "Sandbox overview plane=SANDBOX." : wrongPlaneDetail(),
    ),
  );

  const fakeRails = overviewBody && isRecord(overviewBody.fakeRails) ? overviewBody.fakeRails : null;
  const fakeRailsOk = fakeRails !== null && fakeRails.ok === true;
  let fakeRailsMessage = "blocked";
  if (fakeRails) {
    if (typeof fakeRails.message === "string" && fakeRails.message.trim().length > 0) {
      fakeRailsMessage = fakeRails.message.trim();
    }
  }
  checks.push(
    check(
      "FAKE_RAILS_REACHABLE",
      "Sandbox Fake Rails control answers through the core",
      fakeRailsOk,
      fakeRailsOk ? "Sandbox overview fakeRails.ok=true." : fakeRailsDetail(fakeRailsMessage),
    ),
  );

  let contractOk = false;
  let contractDetail: string;
  if (!credentialOk) {
    contractDetail = missing;
  } else if (!loginOk) {
    contractDetail = loginDetail;
  } else {
    const scenarios = await datalab.adminGet("/sandbox/fake-rails/scenarios");
    const list =
      isRecord(scenarios.body) && Array.isArray(scenarios.body.scenarios)
        ? scenarios.body.scenarios
        : [];
    const hasEdfali = list.some(
      (entry) => isRecord(entry) && entry.railCode === "edfali",
    );
    contractOk = scenarios.ok && scenarios.status === 200 && hasEdfali;
    if (contractOk) {
      contractDetail = "Sandbox scenarios API returned the edfali scenario.";
    } else {
      const reason =
        !scenarios.ok || scenarios.status !== 200
          ? httpReason(scenarios)
          : "scenarios[] has no railCode edfali";
      contractDetail = apiContractDetail(reason);
    }
  }
  checks.push(
    check(
      "API_CONTRACT",
      "Reset, seed and preset endpoints are reachable (read-only probe)",
      contractOk,
      contractDetail,
    ),
  );

  return {
    actionId,
    ok: checks.every((entry) => entry.ok),
    checks,
    checkedAt: new Date().toISOString(),
  };
}

async function computeFindCaseBPreflight(actionId: string): Promise<PreflightResult> {
  const checks: PreflightCheck[] = [];
  const requiredKeys = [
    "UAT_VERIFIER_PASSWORD",
    "UAT_OPERATOR_PASSWORD",
    "UAT_CASE_B_OWNER_PASSWORD",
  ];
  const missingKeys = requiredKeys.filter((key) => readSecret(key) === null);
  const joinedMissing = missingKeys.map((key) => missingCredentialDetail(key)).join(" ");
  checks.push(
    check(
      "CREDENTIALS_PRESENT",
      "Data Lab verifier credential is present on this server",
      missingKeys.length === 0,
      missingKeys.length === 0 ? "Credentials present." : joinedMissing,
    ),
  );

  const clients = createReadOnlyClients({ readOnly: true });

  let amlOk = false;
  let amlDetail: string;
  if (missingKeys.includes("UAT_VERIFIER_PASSWORD")) {
    amlDetail = missingCredentialDetail("UAT_VERIFIER_PASSWORD");
  } else {
    const lookup = await lookupCanonicalCase(clients.verifier, false);
    if (lookup.status === "found") {
      amlOk = true;
      amlDetail = `Canonical confidential case ${CANONICAL_CASE_REF} found.`;
    } else if (lookup.status === "upstream") {
      amlDetail = loginFailureDetail(identityEmail("verifier"), "admin", lookup.response);
    } else {
      amlDetail = "The seed has no confidential open case. Report this to the operator; Data Lab does not create one.";
    }
  }
  checks.push(
    check("AML_READ", "Verifier session can read the AML case queue", amlOk, amlDetail),
  );

  let operatorOk = false;
  let operatorDetail: string;
  if (missingKeys.includes("UAT_OPERATOR_PASSWORD")) {
    operatorDetail = missingCredentialDetail("UAT_OPERATOR_PASSWORD");
  } else {
    const operatorEmail = identityEmail("operator");
    const me = await clients.operator.operatorGet("/auth/me");
    if (!me.ok || me.status !== 200) {
      if (
        me.status === 404 ||
        me.code === "USER_NOT_FOUND" ||
        me.code === "ACCOUNT_NOT_FOUND"
      ) {
        operatorDetail = missingAccountDetail(operatorEmail);
      } else {
        operatorDetail = loginFailureDetail(operatorEmail, "admin", me);
      }
    } else {
      const principal =
        isRecord(me.body) && isRecord(me.body.principal) ? me.body.principal : null;
      if (principal === null) {
        operatorDetail = missingAccountDetail(operatorEmail);
      } else if (
        principal.role !== "OPERATOR" ||
        !operatorAuthoritiesValid(principal.authorities)
      ) {
        operatorDetail = `Check failed — ${operatorEmail} does not have the OPERATOR role and 8-key authority set. Ask the operator to run core-rs admin seed-uat.`;
      } else {
        operatorOk = true;
        operatorDetail = "OPERATOR role with the exact 8-key authority set.";
      }
    }
  }
  checks.push(
    check(
      "OPERATOR_ACCOUNT",
      "uat.operator@pg.dev exists with role OPERATOR and no AML authority",
      operatorOk,
      operatorDetail,
    ),
  );

  let merchantOk = false;
  let merchantDetail: string;
  if (missingKeys.includes("UAT_CASE_B_OWNER_PASSWORD")) {
    merchantDetail = missingCredentialDetail("UAT_CASE_B_OWNER_PASSWORD");
  } else {
    const merchantEmail = identityEmail("caseBOwner");
    const payments = await clients.caseBOwner.merchantGet("/payments?page=1&pageSize=1");
    if (!payments.ok || payments.status !== 200) {
      if (
        payments.status === 404 ||
        payments.code === "USER_NOT_FOUND" ||
        payments.code === "ACCOUNT_NOT_FOUND"
      ) {
        merchantDetail = missingAccountDetail(merchantEmail);
      } else {
        merchantDetail = loginFailureDetail(merchantEmail, "merchant", payments);
      }
    } else {
      const list =
        isRecord(payments.body) && Array.isArray(payments.body.payments)
          ? payments.body.payments
          : [];
      const first = list.length > 0 && isRecord(list[0]) ? list[0] : null;
      if (
        first !== null &&
        first.merchantId === CANONICAL_CASE_MERCHANT_ID
      ) {
        merchantOk = true;
        merchantDetail = "Owning merchant fixture account is bound to the canonical Case B merchant.";
      } else {
        merchantDetail = `Check failed — ${merchantEmail} is not bound to the canonical Case B merchant. Ask the operator to run core-rs admin seed-uat.`;
      }
    }
  }
  checks.push(
    check(
      "MERCHANT_ACCOUNT",
      "The owning merchant fixture account exists for the case's merchant",
      merchantOk,
      merchantDetail,
    ),
  );

  return {
    actionId,
    ok: checks.every((entry) => entry.ok),
    checks,
    checkedAt: new Date().toISOString(),
  };
}

export async function preflightAction(
  actionId: string,
  sessionId: string,
): Promise<PreflightResult> {
  const action = getAction(actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  const result =
    action.id === "find-case-b"
      ? await computeFindCaseBPreflight(action.id)
      : await computePreparePreflight(action.id);
  recordPreflight(sessionId, action.id, result);
  return result;
}

export function recordPreflight(
  sessionId: string,
  actionId: string,
  result: { ok: boolean; checkedAt?: string },
): void {
  const parsed = typeof result.checkedAt === "string" ? Date.parse(result.checkedAt) : Number.NaN;
  const at = Number.isFinite(parsed) ? parsed : Date.now();
  let byAction = preflightCache.get(sessionId);
  if (!byAction) {
    byAction = new Map<string, CachedPreflight>();
    preflightCache.set(sessionId, byAction);
  }
  byAction.set(actionId, {
    bootId: PREFLIGHT_BOOT_ID,
    ok: result.ok === true,
    at,
  });
}

export type PreflightCacheState = "missing" | "passed" | "failed";

export function getPreflightCacheState(
  sessionId: string,
  actionId: string,
): PreflightCacheState {
  const byAction = preflightCache.get(sessionId);
  const entry = byAction?.get(actionId);
  if (!entry || entry.bootId !== PREFLIGHT_BOOT_ID) return "missing";
  if (Date.now() - entry.at >= PREFLIGHT_TTL_MS) {
    byAction?.delete(actionId);
    return "missing";
  }
  return entry.ok ? "passed" : "failed";
}
