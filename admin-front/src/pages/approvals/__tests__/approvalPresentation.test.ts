import { describe, expect, it } from "vitest";
import { approvalAuthorityKeys, describeApproval } from "../approvalPresentation";
import type { ApprovalRow } from "../types";

const row = (overrides: Partial<ApprovalRow> = {}): ApprovalRow => ({
    id: "apr-1",
    subjectType: "USER",
    subjectId: "01a255b3-2b0e-7b00-8a00-000000000001",
    domain: "SECURITY",
    kind: "USER_UPDATE",
    state: "PENDING_REVIEW",
    mode: "STANDARD",
    baseVersion: 4,
    makerUserId: "01a255b3-2b0e-7b00-8a00-000000000002",
    makerName: "security@pg.dev",
    checkerName: "",
    makerReason: "activate an accepted staff invitation",
    rejectionReason: null,
    riskAcceptanceNote: null,
    payloadDiff: {},
    createdAt: "2026-12-02T08:00:00.000Z",
    updatedAt: "2026-12-02T08:00:00.000Z",
    expiresAt: "2026-12-03T08:00:00.000Z",
    ratifyDueAt: null,
    expired: false,
    ageHours: 2,
    expiresInHours: 22,
    ...overrides,
});

describe("approval presentation", () => {
    it("describes a staff activation in human language with the current and proposed state", () => {
        const presentation = describeApproval(
            row({
                subjectContext: {
                    contextType: "USER",
                    id: "01a255b3-2b0e-7b00-8a00-000000000001",
                    email: "o@pg.dev",
                    role: "OPERATOR",
                    status: "INVITED",
                    isMaker: false,
                    isChecker: false,
                    mfaRequired: true,
                    passwordSet: true,
                    invitationAccepted: true,
                    authoritiesMap: { "user:read": true, "merchant:read": true },
                },
                payloadDiff: {
                    status: "ACTIVE",
                    checklist: ["SELECTION_REVIEWED"],
                },
            }),
        );

        expect(presentation.title).toBe("Activate staff user");
        expect(presentation.subjectLabel).toBe("o@pg.dev");
        expect(presentation.subjectMeta).toContain("OPERATOR");
        expect(presentation.subjectMeta).toContain("invitation accepted");
        expect(presentation.changes).toEqual(
            expect.arrayContaining([
                expect.objectContaining({ label: "Status", from: "INVITED", to: "ACTIVE", changed: true }),
            ]),
        );
        expect(presentation.badges).toContain("Invitation accepted");
        expect(presentation.badges).toContain("Password set");
        expect(presentation.badges).toContain("MFA required");
        expect(JSON.stringify(presentation)).not.toContain("01a255b3-2b0e-7b00");
    });

    it("never uses the raw subject id when no human label exists", () => {
        const presentation = describeApproval(
            row({
                subjectType: "SOMETHING_NEW",
                subjectId: "01a255b3-2b0e-7b00-8a00-000000000009",
                subjectContext: null,
                payloadDiff: { value: 5 },
            }),
        );
        expect(presentation.subjectLabel).not.toBe("01a255b3-2b0e-7b00-8a00-000000000009");
        expect(presentation.title).toBe("Review approval");
    });

    it("describes merchant suspension as a status change", () => {
        const presentation = describeApproval(
            row({
                subjectType: "MERCHANT",
                subjectId: "01a255b3-2b0e-7b00-8a00-000000000003",
                domain: "MERCHANT",
                payloadDiff: { action: "SUSPEND", reason: "AML review" },
                subjectContext: {
                    contextType: "MERCHANT",
                    tradeName: "Nile Market",
                    status: "ACTIVE",
                    kybStatus: "VERIFIED",
                    riskTier: "LOW",
                },
            }),
        );
        expect(presentation.title).toBe("Suspend merchant");
        expect(presentation.subjectLabel).toBe("Nile Market");
        expect(presentation.changes).toEqual(
            expect.arrayContaining([expect.objectContaining({ label: "Status", from: "ACTIVE", to: "SUSPENDED" })]),
        );
    });

    it("describes a cash-out decision and amount", () => {
        const presentation = describeApproval(
            row({
                subjectType: "CASHOUT_REQUEST",
                domain: "FINANCE",
                payloadDiff: { decision: "HOLD", amount: "1250.0000", currency: "LYD" },
                subjectContext: {
                    contextType: "CASHOUT_REQUEST",
                    merchant: { tradeName: "Nile Market" },
                    state: "PENDING",
                    amount: "1250.0000",
                    currency: "LYD",
                },
            }),
        );
        expect(presentation.title).toBe("Hold cash-out");
        expect(presentation.subjectLabel).toBe("Nile Market");
        expect(presentation.changes).toEqual(
            expect.arrayContaining([
                expect.objectContaining({ label: "State", from: "PENDING", to: "HOLD" }),
                expect.objectContaining({ label: "Amount", from: "1250.0000 LYD", to: "1250.0000 LYD", changed: false }),
            ]),
        );
    });

    it("describes a platform setting change with a readable value", () => {
        const presentation = describeApproval(
            row({
                subjectType: "PLATFORM_SETTING",
                subjectId: "checkout.timeout",
                domain: "SETTINGS",
                payloadDiff: { key: "checkout.timeout", value: 90, reason: "Slow network" },
                subjectContext: { contextType: "PLATFORM_SETTING", currentValue: 60 },
            }),
        );
        expect(presentation.title).toBe("Change platform setting");
        expect(presentation.subjectLabel).toContain("checkout.timeout");
        expect(presentation.changes[0]).toMatchObject({ label: "Value", from: "60", to: "90", changed: true });
    });

    it("flattens authority maps into count and key names", () => {
        expect(approvalAuthorityKeys({ "user:read": true, "merchant:read": false })).toEqual(["user:read"]);
        expect(approvalAuthorityKeys(["a", "b"])).toEqual(["a", "b"]);
        expect(approvalAuthorityKeys(null)).toEqual([]);
    });
});
