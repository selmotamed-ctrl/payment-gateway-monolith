// Read only the selected test records. Evidence contains predicates and HTTP status,
// never applicant fields, bank data, document contents or confidential review data.
import { portalBase } from "../credentials.ts";
import type { ProductResponse } from "../product-client.ts";
import {
  asArray, evidenceRow, isRecord, makeResult, nonEmptyString,
  type EvidenceRow, type VerifierContext,
} from "./support.ts";
import type { VerificationResult } from "./types.ts";

const uuid = (value: unknown): value is string =>
  typeof value === "string" && /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(value);
type Params = Record<string, string>;
type Criteria = Record<string, boolean>;

interface Read {
  path: string;
  matches: (body: Record<string, unknown>) => Criteria;
  publicMerchant?: boolean;
}

function readCheck(checkId: string, reads: (params: Params) => Read[]) {
  return async (params: Params, ctx: VerifierContext): Promise<VerificationResult> => {
    const evidence: EvidenceRow[] = [];
    const observed: string[] = [];
    const finish = (status: VerificationResult["status"], reason?: string) =>
      makeResult(checkId, status, observed, evidence, ctx.now, checkId, { reason });
    for (const [name, value] of Object.entries(params)) {
      if (name === "reportCode" ? !/^[a-zA-Z0-9._-]{1,200}$/.test(value) : !uuid(value)) {
        const reason = name === "reportCode" ? "Use the catalog code." : `Enter the full ${name} UUID.`;
        observed.push(reason);
        return finish("FAILED", reason);
      }
    }
    for (const { path, matches, publicMerchant } of reads(params)) {
      const target = publicMerchant ? path : "/api/v1/admin" + path;
      const response: ProductResponse = publicMerchant
        ? await ctx.clients.verifier.publicGet(portalBase("merchant") + path)
        : await ctx.clients.verifier.adminGet(path);
      const summary = response.status ? `HTTP ${response.status}` : "Unavailable";
      evidence.push(evidenceRow("GET " + target, target, response, summary));
      observed.push(summary);
      if (response.status === 0 || response.status === 401 || response.status === 403 ||
          response.code === "MISSING_CREDENTIAL") {
        return makeResult(checkId, "BLOCKED", observed, evidence, ctx.now, target, {
          reason: "The service or the required read access is unavailable.",
          fixHint: "Check service health and the configured UAT reader's permissions.",
        });
      }
      if (!response.ok || response.status !== 200 || !isRecord(response.body)) return finish("FAILED");
      const criteria = Object.entries(matches(response.body));
      for (const [label, ok] of criteria) observed.push(`${label}: ${ok ? "yes" : "no"}`);
      if (!criteria.length || criteria.some(([, ok]) => !ok)) return finish("FAILED");
    }
    return finish("PASSED");
  };
}

export const registration = readCheck("v3-registration", () => [{
  path: "/api/v1/merchant/auth/me",
  publicMerchant: true,
  matches({ communication, suspended }) {
    const config = isRecord(communication) ? communication : {};
    return {
      "Service available": suspended === false && config.maintenance === null,
      "Email configured": config.emailConfigured === true,
      "Registration enabled": config.registrationEnabled === true,
      "Password reset enabled": config.passwordResetEnabled === true,
    };
  },
}]);

export const submission = readCheck("v3-join-submitted", ({ joinRequestId }) => [{
  path: "/join-requests/" + joinRequestId,
  matches({ joinRequest }) {
    const row = isRecord(joinRequest) ? joinRequest : {};
    const readiness = isRecord(row.readiness) ? row.readiness : {};
    const docs = asArray(row.kybDocuments).filter(isRecord);
    const required = asArray(readiness.requiredDocuments);
    return {
      "Matching self-service request": row.id === joinRequestId && row.onboardingChannel === "SELF_SERVICE",
      "Awaiting review": row.status === "SUBMITTED" || row.status === "IN_REVIEW",
      "Active owner": asArray(row.beneficialOwners).some((owner) => isRecord(owner) && owner.active === true),
      "Payout details saved": readiness.payoutBankReady === true,
      "Required document types uploaded": uuid(row.merchantId) && required.length > 0 &&
        required.every((type) => nonEmptyString(type) !== null && docs.some((doc) =>
          doc.docType === type && doc.joinRequestId === row.id && doc.merchantId === row.merchantId &&
          doc.avStatus === "CLEAN" && (doc.status === "UPLOADED" || doc.status === "ACCEPTED"))),
    };
  },
}]);

export const activation = readCheck("v3-join-approved", ({ joinRequestId }) => [{
  path: "/join-requests/" + joinRequestId,
  matches({ joinRequest }) {
    const row = isRecord(joinRequest) ? joinRequest : {};
    const merchant = isRecord(row.merchant) ? row.merchant : {};
    const approval = isRecord(row.approvalRequest) ? row.approvalRequest : {};
    return {
      "Matching approved request": row.id === joinRequestId && row.status === "APPROVED" && row.decision === "APPROVED",
      "Merchant active and verified": uuid(row.merchantId) && merchant.id === row.merchantId &&
        merchant.status === "ACTIVE" && merchant.kybStatus === "VERIFIED",
      "Linked approval executed": approval.subjectType === "JOIN_REQUEST" && approval.state === "EXECUTED" &&
        uuid(approval.id) && approval.id === row.approvalRequestId,
      "Independent checker": uuid(approval.makerUserId) && uuid(approval.checkerUserId) &&
        approval.makerUserId.toLowerCase() !== approval.checkerUserId.toLowerCase(),
    };
  },
}]);

export const documentReview = readCheck("v3-kyb-accepted", ({ documentId, joinRequestId }) => [{
  path: "/kyb-documents/" + documentId,
  matches({ kybDocument }) {
    const doc = isRecord(kybDocument) ? kybDocument : {};
    return {
      "Matches document and request": doc.id === documentId && doc.joinRequestId === joinRequestId,
      "Clean and available": doc.avStatus === "CLEAN" && doc.contentAvailable === true,
      "Accepted": doc.status === "ACCEPTED" && uuid(doc.reviewedById),
      "Current expiry": doc.expiryState === "VALID" || doc.expiryState === "DUE_SOON",
    };
  },
}]);

export const merchantWorkspace = readCheck("v3-merchant-workspace", ({ merchantId, walletId }) => [{
  path: "/merchants/" + merchantId,
  matches({ merchant }) {
    const shop = isRecord(merchant) ? merchant : {};
    return {
      "Matching active merchant": shop.id === merchantId && shop.status === "ACTIVE" && shop.kybStatus === "VERIFIED",
      "Active LYD wallet": asArray(shop.wallets).some((w) =>
        isRecord(w) && w.id === walletId && w.currency === "LYD" && w.status === "ACTIVE"),
      "Active application assigned to this wallet": asArray(shop.applications).some((app) =>
        isRecord(app) && app.assignedWalletId === walletId && app.status === "ACTIVE"),
    };
  },
}]);

export const assignment = readCheck("v3-app-wallet", ({ merchantId, applicationId, walletId }) => [
  {
    path: "/applications/" + applicationId,
    matches({ application }) {
      const app = isRecord(application) ? application : {};
      return {
        "Matching active application": app.id === applicationId && app.merchantId === merchantId && app.status === "ACTIVE",
        "Assigned wallet matches": app.assignedWalletId === walletId,
      };
    },
  },
  {
    path: "/wallets/" + walletId,
    matches({ wallet }) {
      const row = isRecord(wallet) ? wallet : {};
      return {
        "Same merchant owns the wallet": row.id === walletId && row.merchantId === merchantId,
        "Active LYD wallet": row.status === "ACTIVE" && row.currency === "LYD",
      };
    },
  },
]);

export const reportCatalog = readCheck("v3-report-catalog", ({ reportCode }) => [{
  path: "/report-engine/catalog?page=1&pageSize=200&search=" + encodeURIComponent(reportCode),
  matches({ reports }) {
    const rows = asArray(reports).filter(isRecord).filter((row) => row.code === reportCode);
    const report = rows[0] ?? {};
    return {
      "One exact catalog code visible to the verifier": rows.length === 1,
      "Published version": Number.isSafeInteger(report.version) && Number(report.version) > 0,
      "Default language supported": !!nonEmptyString(report.defaultLocale) &&
        asArray(report.supportedLocales).includes(report.defaultLocale),
    };
  },
}]);
