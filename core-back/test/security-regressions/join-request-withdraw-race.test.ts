import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { randomUUID } from "node:crypto";
import { client } from "../../prisma/client";
import { merchantInternalRouter } from "../../api/internal/merchant";
import { dbAvailable, startApp, type TestApp } from "../admin-slice/harness";
import type { Principal } from "../../api/middleware/authDoubleCheck";

/**
 * `POST /onboarding/join-request/withdraw` read the join request, then wrote DRAFT unconditionally. A checker
 * approving between the read and the write had the decision overwritten: the request went back to DRAFT and lost
 * its approval link while the merchant was already activated. The write is now compare-and-set on the status and
 * refuses when the linked approval has been approved.
 */

let app: TestApp;
const created: { merchants: string[]; users: string[]; approvals: string[] } = { merchants: [], users: [], approvals: [] };

const setup = async (joinStatus: string, approvalState: string | null) => {
  const merchant = await client.merchant.create({
    data: {
      legalName: "Withdraw race",
      tradeName: "Withdraw race",
      status: "PENDING",
      kybStatus: "UNVERIFIED",
      riskTier: "STANDARD",
      onboardingChannel: "SELF_SERVICE",
      country: "LY",
      contactEmail: `withdraw-${randomUUID()}@example.test`,
    },
  });
  created.merchants.push(merchant.id);
  const user = await client.user.create({
    data: {
      merchantId: merchant.id,
      email: `withdraw-${randomUUID()}@example.test`,
      role: "MERCHANT_ADMIN",
      authoritiesMap: ["onboarding:write"],
      status: "ACTIVE",
    },
  });
  created.users.push(user.id);
  let approvalRequestId: string | null = null;
  if (approvalState) {
    const approval = await client.approvalRequest.create({
      data: {
        subjectType: "JOIN_REQUEST",
        subjectId: merchant.id,
        payloadDiffJson: {},
        makerUserId: user.id,
        state: approvalState as never,
      },
    });
    created.approvals.push(approval.id);
    approvalRequestId = approval.id;
  }
  const joinRequest = await client.joinRequest.create({
    data: {
      merchantId: merchant.id,
      submittedByUserId: user.id,
      status: joinStatus as never,
      onboardingChannel: "SELF_SERVICE",
      slaDueAt: new Date(Date.now() + 86_400_000),
      proposedRiskTier: "STANDARD",
      fourEyesRequired: false,
      fourEyesReasons: [],
      approvalRequestId,
    },
  });
  const principal: Principal = {
    kind: "session",
    userId: user.id,
    role: "MERCHANT_ADMIN",
    merchantId: merchant.id,
    applicationId: null,
    authorities: ["onboarding:write"],
    scopes: [],
    tokenId: null,
    sessionId: null,
    sessionChannel: "merchant" as never,
  };
  app.setPrincipal(principal);
  return { joinRequest, approvalRequestId };
};

beforeAll(async () => {
  if (!dbAvailable) return;
  app = await startApp([merchantInternalRouter]);
});

afterAll(async () => {
  if (!dbAvailable) return;
  await app.close();
  await client.joinRequest.deleteMany({ where: { merchantId: { in: created.merchants } } }).catch(() => undefined);
  await client.approvalRequest.deleteMany({ where: { id: { in: created.approvals } } }).catch(() => undefined);
});

describe.skipIf(!dbAvailable)("join request withdraw", () => {
  test("a request whose approval was already approved cannot be withdrawn back to DRAFT", async () => {
    const { joinRequest, approvalRequestId } = await setup("PENDING_CHECKER", "APPROVED");
    const result = await app.request("POST", "/onboarding/join-request/withdraw", { reason: "changed my mind" });
    expect(result.status).toBe(409);
    expect(result.json.code).toBe("JOIN_REQUEST_NOT_WITHDRAWABLE");
    const after = await client.joinRequest.findUnique({ where: { id: joinRequest.id } });
    expect(after?.status).toBe("PENDING_CHECKER");
    expect(after?.approvalRequestId).toBe(approvalRequestId);
  });

  test("a request with a pending approval is withdrawn and the approval is closed", async () => {
    const { joinRequest, approvalRequestId } = await setup("PENDING_CHECKER", "PENDING_REVIEW");
    const result = await app.request("POST", "/onboarding/join-request/withdraw", {});
    expect(result.status).toBe(200);
    expect(result.json.status).toBe("DRAFT");
    const after = await client.joinRequest.findUnique({ where: { id: joinRequest.id } });
    expect(after?.status).toBe("DRAFT");
    expect(after?.approvalRequestId).toBeNull();
    const approval = await client.approvalRequest.findUnique({ where: { id: approvalRequestId! } });
    expect(approval?.state).toBe("REJECTED");
    const audit = await client.auditLog.findFirst({
      where: { action: "JOIN_REQUEST_WITHDRAWN_BY_MERCHANT", entityId: joinRequest.id },
    });
    expect((audit?.afterJson as Record<string, unknown>)?.merchantId).toBe(joinRequest.merchantId);
  });

  test("a stale link to a rejected approval does not block the withdraw", async () => {
    const { joinRequest } = await setup("IN_REVIEW", "REJECTED");
    const result = await app.request("POST", "/onboarding/join-request/withdraw", {});
    expect(result.status).toBe(200);
    const after = await client.joinRequest.findUnique({ where: { id: joinRequest.id } });
    expect(after?.status).toBe("DRAFT");
  });

  test("a request without an approval is withdrawn", async () => {
    const { joinRequest } = await setup("SUBMITTED", null);
    const result = await app.request("POST", "/onboarding/join-request/withdraw", {});
    expect(result.status).toBe(200);
    const after = await client.joinRequest.findUnique({ where: { id: joinRequest.id } });
    expect(after?.status).toBe("DRAFT");
  });
});
