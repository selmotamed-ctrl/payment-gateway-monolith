import type { VerificationResult, VerificationStatus } from "./types.ts";
import { VERIFIER_SPECS } from "../../catalog/l5/verifiers.ts";
import { redactString } from "../redact.ts";
import type { ProductResponse, VerifierClients } from "../product-client.ts";

export interface VerifierContext {
  clients: VerifierClients;
  lastPreparedLinkKey: string | null;
  now: Date;
}

export interface EvidenceRow {
  label: string;
  target: string;
  httpStatus: number | null;
  summary: string;
}

export interface ResultOverrides {
  reason?: string | null;
  fixHint?: string | null;
}

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function nonEmptyString(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function numberValue(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

export function booleanValue(value: unknown): boolean | null {
  return typeof value === "boolean" ? value : null;
}

export function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

export function normalizeMoney(value: unknown): string | null {
  if (typeof value === "string" && value.trim().length > 0) return value.trim();
  if (typeof value === "number" && Number.isFinite(value)) return value.toFixed(4);
  return null;
}

export function moneyEquals(value: unknown, expected: string): boolean {
  return normalizeMoney(value) === expected;
}

export function isZeroDecimal(value: unknown): boolean {
  if (typeof value === "number") return Number.isFinite(value) && value === 0;
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (!/^-?\d+(?:\.\d+)?$/.test(trimmed)) return false;
    return Number(trimmed) === 0;
  }
  return false;
}

export function httpStatusOf(response: ProductResponse): number | null {
  return response.status > 0 ? response.status : null;
}

export function responseCode(response: ProductResponse): string {
  const code = typeof response.code === "string" ? response.code.trim() : "";
  return code.length > 0 ? code : `HTTP_${response.status}`;
}

export function shortHttpSummary(response: ProductResponse): string {
  const status = response.status > 0 ? String(response.status) : "network error";
  const code = typeof response.code === "string" && response.code.length > 0 ? ` ${response.code}` : "";
  return redactString(`HTTP ${status}${code}`);
}

export function evidenceRow(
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

export function staticEvidence(label: string, target: string, summary: string): EvidenceRow {
  return { label, target, httpStatus: null, summary: redactString(summary) };
}

export function makeResult(
  checkId: string,
  status: VerificationStatus,
  observed: string[],
  evidence: EvidenceRow[],
  now: Date,
  defaultTarget: string,
  overrides: ResultOverrides = {},
): VerificationResult {
  const spec = VERIFIER_SPECS[checkId];
  const expected = spec ? [...spec.expected] : [];
  const safeObserved = (observed.length > 0 ? observed : ["No observation recorded."]).map((line) =>
    redactString(String(line)),
  );
  const fallbackSummary = safeObserved[0] ?? "No observation recorded.";
  const safeEvidence: EvidenceRow[] = (evidence.length > 0
    ? evidence
    : [staticEvidence(`Verifier ${checkId}`, defaultTarget, fallbackSummary)]
  ).map((row) => ({
    label: redactString(nonEmptyString(row.label) ?? `Verifier ${checkId}`),
    target: redactString(nonEmptyString(row.target) ?? defaultTarget),
    httpStatus:
      typeof row.httpStatus === "number" && Number.isFinite(row.httpStatus)
        ? Math.trunc(row.httpStatus)
        : null,
    summary: redactString(nonEmptyString(row.summary) ?? fallbackSummary),
  }));
  let reason: string | null = null;
  let fixHint: string | null = null;
  if (status === "PASSED") {
    reason = null;
    fixHint = null;
  } else if (status === "FAILED") {
    reason = overrides.reason ?? spec?.failedReason ?? "The check failed.";
    fixHint = overrides.fixHint ?? spec?.failedFixHint ?? "Fix the observed condition and press Check now again.";
  } else if (status === "BLOCKED") {
    reason = overrides.reason ?? "A prerequisite for this check is missing.";
    fixHint = overrides.fixHint ?? "Fix the prerequisite and press Check now again.";
  } else {
    reason = overrides.reason ?? spec?.notVerifiedReason ?? spec?.failedReason ?? "This check is not verified on this host.";
    fixHint = overrides.fixHint ?? spec?.notVerifiedFixHint ?? spec?.failedFixHint ?? null;
  }
  const checked =
    now instanceof Date && Number.isFinite(now.getTime()) ? now.toISOString() : new Date().toISOString();
  return {
    checkId,
    status,
    observed: safeObserved,
    expected,
    reason,
    fixHint,
    checkedAt: checked,
    evidence: safeEvidence,
  };
}

export function passed(
  checkId: string,
  observed: string[],
  evidence: EvidenceRow[],
  ctx: VerifierContext,
  defaultTarget: string,
): VerificationResult {
  return makeResult(checkId, "PASSED", observed, evidence, ctx.now, defaultTarget);
}

export function failed(
  checkId: string,
  observed: string[],
  evidence: EvidenceRow[],
  ctx: VerifierContext,
  defaultTarget: string,
  overrides: ResultOverrides = {},
): VerificationResult {
  return makeResult(checkId, "FAILED", observed, evidence, ctx.now, defaultTarget, overrides);
}

export function blockedPlaneMismatch(
  checkId: string,
  observed: string[],
  evidence: EvidenceRow[],
  ctx: VerifierContext,
  defaultTarget: string,
): VerificationResult {
  const reason =
    "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.";
  const fixHint = "Check the Sandbox core on port 4005 and the admin edge sandbox pool.";
  return makeResult(checkId, "BLOCKED", observed, evidence, ctx.now, defaultTarget, {
    reason,
    fixHint,
  });
}

function stripTrailingPeriod(value: string): string {
  let out = value.trim();
  while (out.endsWith(".")) out = out.slice(0, -1).trim();
  return out;
}

export function blockedForResponse(
  response: ProductResponse,
  checkId: string,
  path: string,
  service: string,
  observed: string[],
  evidence: EvidenceRow[],
  ctx: VerifierContext,
  defaultTarget: string,
  includeUnauthorized = true,
): VerificationResult | null {
  const missing = response.code === "MISSING_CREDENTIAL";
  const unauthorized = includeUnauthorized && response.status === 401;
  const unreachable = response.status === 0;
  if (!missing && !unauthorized && !unreachable) return null;

  let reason: string;
  let fixHint: string;
  if (missing) {
    const match = /Missing server credential:\s*([A-Z0-9_]+)\.?/.exec(response.message ?? "");
    const key = match && match[1] ? match[1] : "UAT_VERIFIER_PASSWORD";
    reason = `Missing server credential: ${key}.`;
    fixHint = `Ask the operator to deploy the UAT service with LoadCredential ${key.toLowerCase()}.`;
  } else {
    const rawDetail = unreachable
      ? nonEmptyString(response.message) ?? "network error"
      : `HTTP ${response.status}`;
    const detail = stripTrailingPeriod(rawDetail);
    reason = `The product endpoint ${path} could not be reached: ${detail}.`;
    fixHint = `Check the ${service} service on 127.0.0.1 and press Check now again.`;
  }
  const safeObserved = observed.length > 0 ? observed : [reason];
  const safeEvidence =
    evidence.length > 0
      ? evidence
      : [staticEvidence(`GET ${path}`, defaultTarget, reason)];
  return makeResult(checkId, "BLOCKED", safeObserved, safeEvidence, ctx.now, defaultTarget, {
    reason: redactString(reason),
    fixHint: redactString(fixHint),
  });
}
