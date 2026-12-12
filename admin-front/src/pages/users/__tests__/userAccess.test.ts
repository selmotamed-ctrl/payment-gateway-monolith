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
        expect(userAccessCapabilities({ "user:read": true })).toMatchObject({
            manageAccess: false,
            manageSecurity: false,
            viewSecurity: false,
            viewApprovals: false,
            assignRoles: false,
        });
        expect(userAccessCapabilities({ "user:write": true, "security:read": true })).toMatchObject({
            manageAccess: true,
            manageSecurity: false,
            viewSecurity: true,
            viewApprovals: true,
            assignRoles: true,
        });
        expect(userAccessCapabilities({ "security:write": true })).toMatchObject({
            manageAccess: true,
            manageSecurity: true,
            viewSecurity: true,
            viewApprovals: true,
            assignRoles: true,
        });
        expect(userAccessCapabilities({ "role:assign": true })).toMatchObject({
            manageAccess: false,
            assignRoles: true,
        });
        expect(userAccessCapabilities({ "*": true })).toMatchObject({
            manageAccess: true,
            manageSecurity: true,
            viewSecurity: true,
            viewApprovals: true,
            assignRoles: true,
        });
    });

    it("builds a draft and a payload with only the changed fields", () => {
        const draft = buildUserAccessDraft(user);
        expect(draft).toMatchObject({
            role: "OPERATOR",
            status: "ACTIVE",
            authorities: "user:read, security:read",
            roleIds: [],
            directAuthorities: [],
            deniedAuthorities: [],
            baselineAuthorities: ["user:read", "security:read"],
            baselineDeniedAuthorities: [],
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

    it("sends explicit empty RBAC arrays when roles, direct grants, or denies are cleared", () => {
        const rbacUser = {
            ...user,
            assignedRoles: [{ id: "role-1", name: "Viewer" }],
            directAuthorities: ["user:read"],
            deniedAuthorities: ["merchant:write"],
        };
        const draft = {
            ...buildUserAccessDraft(rbacUser),
            roleIds: [],
            directAuthorities: [],
            deniedAuthorities: [],
        };
        const { payload } = userAccessPayload(rbacUser, draft, [], "clear");
        expect(payload.roleIds).toEqual([]);
        expect(payload.directAuthorities).toEqual([]);
        expect(payload.deniedAuthorities).toEqual([]);
    });

    it("sends role ids and direct override deltas only when they change", () => {
        const draft = buildUserAccessDraft(user);
        const withRole = { ...draft, roleIds: ["role-1"] };
        expect(userAccessPayload(user, withRole, [], "role").payload).toMatchObject({ roleIds: ["role-1"] });

        const withDirect = { ...draft, directAuthorities: ["finance:read"], deniedAuthorities: ["velocity:write"] };
        expect(userAccessPayload(user, withDirect, [], "direct").payload).toMatchObject({
            directAuthorities: ["finance:read"],
            deniedAuthorities: ["velocity:write"],
        });
    });
});
