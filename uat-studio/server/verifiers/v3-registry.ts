// v3 Check Now verifier registry (separate from the legacy 40-verifier L5 registry).
import { V3_VERIFIER_SPECS } from "../../catalog/verifiers-v3.ts";
import * as onboarding from "./onboarding.ts";
import type { VerificationResult } from "./types.ts";
import { makeResult, staticEvidence, type VerifierContext } from "./support.ts";
import {
  verifyV3Communication,
  verifyV3ShopReader,
  verifyV3EdfaliChain,
  verifyV3SandboxRoutes,
  connectorCheck,
  verifyV3ConnectorSale,
  verifyV3AdminDashboard,
  verifyV3AmlScreenings,
  verifyV3CurrencySync,
  verifyV3AdminSession,
  verifyV3DevMerchantScope,
  verifyV3FourWayMatch,
  verifyV3PaymentSettledBalanced,
  verifyV3SandboxDemoWorkspace,
  verifyV3StackHealth,
} from "./v3.ts";

export type V3VerifierHandler = (
  params: Record<string, string>,
  ctx: VerifierContext,
) => Promise<VerificationResult>;

export const V3_VERIFIER_IDS: string[] = Object.keys(V3_VERIFIER_SPECS).sort();

export const V3_PARAMS_BY_CHECK: Record<string, { allowed: string[]; required: string[] }> =
  Object.fromEntries(
    Object.entries(V3_VERIFIER_SPECS).map(([checkId, spec]) => [
      checkId,
      { allowed: [...spec.params], required: [...spec.requiredParams] },
    ]),
  );

const V3_HANDLERS: Record<string, V3VerifierHandler> = {
  "v3-registration": onboarding.registration,
  "v3-join-submitted": onboarding.submission,
  "v3-join-approved": onboarding.activation,
  "v3-kyb-accepted": onboarding.documentReview,
  "v3-merchant-workspace": onboarding.merchantWorkspace,
  "v3-app-wallet": onboarding.assignment,
  "v3-report-catalog": onboarding.reportCatalog,
  "v3-currency-sync": verifyV3CurrencySync,
  "v3-communication": verifyV3Communication,
  "v3-shop-reader": verifyV3ShopReader,
  "v3-edfali-chain": verifyV3EdfaliChain,
  "v3-sandbox-routes": verifyV3SandboxRoutes,
  "v3-connector-draft": connectorCheck("draft"),
  "v3-connector-import": connectorCheck("import"),
  "v3-connector-credential": connectorCheck("credential"),
  "v3-connector-release": connectorCheck("release"),
  "v3-connector-sale": verifyV3ConnectorSale,
  "v3-stack-health": verifyV3StackHealth,
  "v3-admin-session": verifyV3AdminSession,
  "v3-dev-merchant-scope": verifyV3DevMerchantScope,
  "v3-sandbox-demo-workspace": verifyV3SandboxDemoWorkspace,
  "v3-payment-settled-balanced": verifyV3PaymentSettledBalanced,
  "v3-four-way-match": verifyV3FourWayMatch,
  "v3-admin-dashboard": verifyV3AdminDashboard,
  "v3-aml-screenings": verifyV3AmlScreenings,
};

export async function runV3Verifier(
  checkId: string,
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const spec = V3_VERIFIER_SPECS[checkId];
  if (!spec) {
    throw new Error(`Unknown v3 verifier check: ${checkId}`);
  }
  for (const name of spec.requiredParams) {
    const value = params[name];
    if (typeof value !== "string" || value.trim().length === 0) {
      const reason = `Missing required parameter: ${name}.`;
      return makeResult(
        checkId,
        "FAILED",
        [reason],
        [staticEvidence("Request validation", `/api/v1/admin/… (${checkId})`, reason)],
        ctx.now,
        `/api/v1/admin/… (${checkId})`,
        { reason, fixHint: `Enter ${name} from the step walkthrough and press Check Now again.` },
      );
    }
  }
  const handler = V3_HANDLERS[checkId];
  if (!handler) {
    throw new Error(`Missing v3 verifier handler: ${checkId}`);
  }
  return handler(params, ctx);
}
