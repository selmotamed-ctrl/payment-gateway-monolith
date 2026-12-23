import { HttpError } from "../http.ts";
import { VERIFIER_SPECS } from "../../catalog/l5/verifiers.ts";
import type { VerificationResult } from "./types.ts";
import { makeResult, staticEvidence } from "./support.ts";
import type { VerifierContext } from "./support.ts";
import {
  verifyCaseABankApprove,
  verifyCaseAHealthyScenario,
  verifyCaseAInitiate,
  verifyCaseANoCharge,
  verifyCaseAReady,
  verifyCaseAReplay,
  verifyCaseAResolved,
  verifyCaseATimeout,
} from "./case-a.ts";
import {
  verifyCaseBLookup,
  verifyCaseBMerchantRow,
  verifyCaseBOperatorDenied,
  verifyCaseBReviewerDetail,
  verifyCaseBReviewerList,
  verifyCaseBSameRecord,
} from "./case-b.ts";
import {
  verifyA13BackupOverview,
  verifyA13DeltaStatus,
  verifyA13Limits,
  verifyA13RestoreDrill,
  verifyA13VaultControls,
  verifyA13VaultSummary,
} from "./a13.ts";
import {
  verifyAreaA01JobsOutbox,
  verifyAreaA02Routes,
  verifyAreaA03Merchants,
  verifyAreaA04PaySummary,
  verifyAreaA05Transactions,
  verifyAreaA06JournalEntry,
  verifyAreaA07Cashouts,
  verifyAreaA08Approvals,
  verifyAreaA09AmlQueue,
  verifyAreaA10AmlReports,
  verifyAreaA11OperatorCases,
  verifyAreaA12FakeRails,
  verifyAreaA14PlatformSettings,
  verifyAreaA15Users,
  verifyAreaA16Communication,
  verifyAreaA17Portals,
  verifyAreaA18Guide,
} from "./areas.ts";
import {
  verifyDatalabCaseAReady,
  verifyDatalabCaseBReady,
  verifyDatalabCredentials,
} from "./datalab.ts";

export type { VerifierContext } from "./support.ts";

type VerifierHandler = (
  params: Record<string, string>,
  ctx: VerifierContext,
) => Promise<VerificationResult>;

export const VERIFIER_IDS: string[] = Object.keys(VERIFIER_SPECS).sort();

export const PARAMS_BY_CHECK: Record<string, { allowed: string[]; required: string[] }> =
  Object.fromEntries(
    Object.entries(VERIFIER_SPECS).map(([checkId, spec]) => [
      checkId,
      { allowed: [...spec.params], required: [...spec.requiredParams] },
    ]),
  );

const HANDLERS: Record<string, VerifierHandler> = {
  "case-a-ready": verifyCaseAReady,
  "case-a-initiate": verifyCaseAInitiate,
  "case-a-timeout": verifyCaseATimeout,
  "case-a-no-charge": verifyCaseANoCharge,
  "case-a-healthy-scenario": verifyCaseAHealthyScenario,
  "case-a-bank-approve": verifyCaseABankApprove,
  "case-a-resolved": verifyCaseAResolved,
  "case-a-replay": verifyCaseAReplay,
  "case-b-lookup": verifyCaseBLookup,
  "case-b-reviewer-list": verifyCaseBReviewerList,
  "case-b-reviewer-detail": verifyCaseBReviewerDetail,
  "case-b-operator-denied": verifyCaseBOperatorDenied,
  "case-b-merchant-row": verifyCaseBMerchantRow,
  "case-b-same-record": verifyCaseBSameRecord,
  "a13-vault-summary": verifyA13VaultSummary,
  "a13-vault-controls": verifyA13VaultControls,
  "a13-backup-overview": verifyA13BackupOverview,
  "a13-delta-status": verifyA13DeltaStatus,
  "a13-restore-drill": verifyA13RestoreDrill,
  "a13-limits": verifyA13Limits,
  "datalab-credentials": verifyDatalabCredentials,
  "datalab-case-a-ready": verifyDatalabCaseAReady,
  "datalab-case-b-ready": verifyDatalabCaseBReady,
  "area-a01-jobs-outbox": verifyAreaA01JobsOutbox,
  "area-a02-routes": verifyAreaA02Routes,
  "area-a03-merchants": verifyAreaA03Merchants,
  "area-a04-pay-summary": verifyAreaA04PaySummary,
  "area-a05-transactions": verifyAreaA05Transactions,
  "area-a06-journal-entry": verifyAreaA06JournalEntry,
  "area-a07-cashouts": verifyAreaA07Cashouts,
  "area-a08-approvals": verifyAreaA08Approvals,
  "area-a09-aml-queue": verifyAreaA09AmlQueue,
  "area-a10-aml-reports": verifyAreaA10AmlReports,
  "area-a11-operator-cases": verifyAreaA11OperatorCases,
  "area-a12-fake-rails": verifyAreaA12FakeRails,
  "area-a14-platform-settings": verifyAreaA14PlatformSettings,
  "area-a15-users": verifyAreaA15Users,
  "area-a16-communication": verifyAreaA16Communication,
  "area-a17-portals": verifyAreaA17Portals,
  "area-a18-guide": verifyAreaA18Guide,
};

function defaultTargetFor(checkId: string): string {
  if (checkId.startsWith("case-a-")) return "/api/v1/pay/";
  if (checkId.startsWith("case-b-")) return "/api/v1/admin/aml/cases";
  if (checkId.startsWith("a13-")) return "/api/v1/admin/object-storage/summary";
  if (checkId.startsWith("datalab-")) return "/api/v1/admin/sandbox/overview";
  if (checkId === "area-a04-pay-summary") return "/api/v1/pay/";
  return "/api/v1/admin/system/jobs-outbox/summary";
}

export async function runVerifier(
  checkId: string,
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const spec = VERIFIER_SPECS[checkId];
  if (!spec) {
    throw new HttpError(404, "VERIFIER_NOT_FOUND", "Unknown verifier check.");
  }
  const safeParams: Record<string, string> = isPlainParams(params) ? params : {};
  for (const name of spec.requiredParams) {
    const value = safeParams[name];
    if (typeof value !== "string" || value.length === 0) {
      const reason = `Missing required parameter: ${name}.`;
      const fixHint = `Enter ${name} from the case walk and press Check now again.`;
      const target = defaultTargetFor(checkId);
      return makeResult(
        checkId,
        "FAILED",
        [reason],
        [staticEvidence("Request validation", target, reason)],
        ctx.now,
        target,
        { reason, fixHint },
      );
    }
  }
  const handler = HANDLERS[checkId];
  if (!handler) {
    throw new HttpError(404, "VERIFIER_NOT_FOUND", "Unknown verifier check.");
  }
  return handler(safeParams, ctx);
}

function isPlainParams(value: unknown): value is Record<string, string> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  for (const entry of Object.values(value)) {
    if (typeof entry !== "string") return false;
  }
  return true;
}
