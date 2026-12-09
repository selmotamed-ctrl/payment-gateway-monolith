import { describe, expect, it } from "vitest";
import {
    authorityKeys,
    buildUserAccessDraft,
    parseAuthorities,
    userAccessCapabilities,
    userAccessChanges,
    userAccessPayload,
} from "@/components/users/userAccess";

const user = {
    role: "OPERATOR",
    status: "ACTIVE",
    authoritiesMap: { "user:read": true, security: ["read"] },
    isMaker: false,
    isChecker: false,
    mfaRequired: true,
    version: 42,
};

describe("staff user access helpers", () => {
    it("projects both authority map shapes", () => {
        expect(authorityKeys(user.authoritiesMap)).toEqual(["user:read", "security:read"]);
        expect(authorityKeys(["a:read", "b:write"])).toEqual(["a:read", "b:write"]);
        expect(parseAuthorities("user:read, merchant:read\nsecurity:write")).toEqual([
            "user:read",
            "merchant:read",
            "security:write",
        ]);
    });

    it("derives management and visibility capabilities", () => {
        expect(userAccessCapabilities({ "user:read": true })).toEqual({
            manageAccess: false,
            manageSecurity: false,
            viewSecurity: false,
            viewApprovals: false,
        });
        expect(userAccessCapabilities({ "user:write": true, "security:read": true })).toEqual({
            manageAccess: true,
            manageSecurity: false,
            viewSecurity: true,
            viewApprovals: true,
        });
        expect(userAccessCapabilities({ "security:write": true })).toEqual({
            manageAccess: true,
            manageSecurity: true,
            viewSecurity: true,
            viewApprovals: true,
        });
        expect(userAccessCapabilities({ "*": true })).toEqual({
            manageAccess: true,
            manageSecurity: true,
            viewSecurity: true,
            viewApprovals: true,
        });
    });

    it("builds a draft and a payload with only the changed fields", () => {
        const draft = buildUserAccessDraft(user);
        expect(draft).toEqual({
            role: "OPERATOR",
            status: "ACTIVE",
            authorities: "user:read, security:read",
            isMaker: false,
            isChecker: false,
            mfaRequired: true,
        });
        expect(userAccessChanges(user, draft).changed).toBe(false);

        const changed = { ...draft, status: "SUSPENDED", mfaRequired: false };
        const next = userAccessChanges(user, changed);
        expect(next.status).toBe(true);
        expect(next.mfaRequired).toBe(true);
        expect(next.changed).toBe(true);
        const { payload } = userAccessPayload(user, changed, ["SELECTION_REVIEWED"], "test");
        expect(payload).toMatchObject({
            status: "SUSPENDED",
            mfaRequired: false,
            reason: "test",
            checklist: ["SELECTION_REVIEWED"],
            baseVersion: 42,
        });
        expect(payload).not.toHaveProperty("role");
        expect(payload).not.toHaveProperty("authorities");
    });

    it("sends an explicit empty authority map when every authority is cleared", () => {
        const draft = { ...buildUserAccessDraft(user), authorities: "" };
        const { payload } = userAccessPayload(user, draft, [], "clear");
        expect(payload.authorities).toEqual({});
    });
});
