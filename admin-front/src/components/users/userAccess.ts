import { ADMIN_ROLES } from "@/utils/authorities";

/** Editable governed fields of a staff user. */
export type UserAccessDraft = {
    role: string;
    status: string;
    /** @deprecated kept for legacy payloads; the matrix uses direct/denied. */
    authorities: string;
    roleIds: string[];
    directAuthorities: string[];
    deniedAuthorities: string[];
    /** Effective authorities when the form was opened, for an honest change preview. */
    baselineAuthorities?: string[];
    baselineDeniedAuthorities?: string[];
    baselineRole?: string;
    baselineStatus?: string;
    baselineIsMaker?: boolean;
    baselineIsChecker?: boolean;
    baselineMfaRequired?: boolean;
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
};

export type AssignedRole = {
    id: string;
    slug?: string;
    name: string;
    isSystem?: boolean;
    status?: string;
    authorityCount?: number;
    authorityKeys?: string[];
};

export type UserAccessCapabilities = {
    manageAccess: boolean;
    manageSecurity: boolean;
    viewSecurity: boolean;
    viewApprovals: boolean;
    assignRoles?: boolean;
};

export type UserAccessSource = {
    role: string;
    status: string;
    authoritiesMap: unknown;
    assignedRoles?: AssignedRole[];
    directAuthorities?: string[];
    deniedAuthorities?: string[];
    effectiveAuthorities?: string[];
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
    version?: number;
};

export const USER_STATUSES = ["INVITED", "ACTIVE", "SUSPENDED", "DISABLED"] as const;

export const USER_EDIT_CHECKS = [
    { key: "SELECTION_REVIEWED", label: "User and requested changes reviewed" },
    { key: "STATUS_IMPACT_REVIEWED", label: "Status and access impact reviewed" },
    { key: "NOTIFICATION_PLANNED", label: "User notification planned" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to make the change confirmed" },
] as const;

export const authorityKeys = (map: unknown): string[] => {
    if (Array.isArray(map)) {
        return map.filter((value): value is string => typeof value === "string").filter(Boolean);
    }
    if (!map || typeof map !== "object") return [];
    const keys: string[] = [];
    for (const [key, value] of Object.entries(map as Record<string, unknown>)) {
        if (value === true) {
            keys.push(key);
        } else if (Array.isArray(value)) {
            for (const item of value) {
                if (typeof item === "string" && item.length > 0) {
                    keys.push(key.includes(":") ? key : `${key}:${item}`);
                }
            }
        } else if (typeof value === "string" && value.length > 0) {
            keys.push(key.includes(":") ? key : `${key}:${value}`);
        }
    }
    return keys;
};

export const parseAuthorities = (value: string): string[] =>
    Array.from(
        new Set(
            value
                .split(/[, \n]+/)
                .map((item) => item.trim())
                .filter((item) => item.length >= 2 && item.length <= 64),
        ),
    );

export const authorityRecord = (keys: string[]): Record<string, string[]> =>
    Object.fromEntries(keys.map((key) => [key, [] as string[]]));

/** A map entry counts when it is `true`, an array/string (projected UI shape), or the wildcard. */
const record = (map: unknown): Record<string, unknown> | null =>
    map && typeof map === "object" && !Array.isArray(map) ? (map as Record<string, unknown>) : null;

const holds = (map: unknown, authority: string): boolean => {
    const entries = record(map);
    if (!entries) return false;
    const value = entries[authority];
    return value === true || Array.isArray(value) || (typeof value === "string" && value.length > 0);
};

/**
 * Mirror of the backend capabilities for the current viewer. The server re-checks every write;
 * this only decides what the console may offer.
 */
export const userAccessCapabilities = (map: unknown): UserAccessCapabilities => {
    const wildcard = record(map)?.["*"] === true;
    const viewSecurity = wildcard || holds(map, "security:read") || holds(map, "security:write");
    const manageAccess = wildcard || holds(map, "user:write") || holds(map, "security:write");
    return {
        manageAccess,
        manageSecurity: wildcard || holds(map, "security:write"),
        viewSecurity,
        viewApprovals: viewSecurity || wildcard || holds(map, "approval:read"),
        assignRoles: manageAccess || wildcard || holds(map, "role:assign"),
    };
};

export const buildUserAccessDraft = (user: UserAccessSource): UserAccessDraft => ({
    role: user.role,
    status: user.status,
    authorities: (user.effectiveAuthorities ?? authorityKeys(user.authoritiesMap)).join(", "),
    roleIds: (user.assignedRoles ?? []).map((role) => role.id),
    directAuthorities: user.directAuthorities ?? [],
    deniedAuthorities: user.deniedAuthorities ?? [],
    baselineAuthorities: user.effectiveAuthorities ?? authorityKeys(user.authoritiesMap),
    baselineDeniedAuthorities: user.deniedAuthorities ?? [],
    baselineRole: user.role,
    baselineStatus: user.status,
    baselineIsMaker: Boolean(user.isMaker),
    baselineIsChecker: Boolean(user.isChecker),
    baselineMfaRequired: Boolean(user.mfaRequired),
    isMaker: Boolean(user.isMaker),
    isChecker: Boolean(user.isChecker),
    mfaRequired: Boolean(user.mfaRequired),
});

export type UserAccessChanges = {
    role: boolean;
    status: boolean;
    authorities: boolean;
    roles: boolean;
    direct: boolean;
    denied: boolean;
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
    changed: boolean;
};

const sameSet = (left: string[], right: string[]): boolean => {
    const a = [...left].sort();
    const b = [...right].sort();
    return a.length === b.length && a.every((value, index) => value === b[index]);
};

export const userAccessChanges = (user: UserAccessSource, draft: UserAccessDraft): UserAccessChanges => {
    const role = draft.role !== user.role;
    const status = draft.status !== user.status;
    const nextAuthorities = parseAuthorities(draft.authorities);
    const authorities = !sameSet(nextAuthorities, authorityKeys(user.authoritiesMap));
    const roles = !sameSet(draft.roleIds ?? [], (user.assignedRoles ?? []).map((entry) => entry.id));
    const direct = !sameSet(draft.directAuthorities ?? [], user.directAuthorities ?? []);
    const denied = !sameSet(draft.deniedAuthorities ?? [], user.deniedAuthorities ?? []);
    const isMaker = draft.isMaker !== Boolean(user.isMaker);
    const isChecker = draft.isChecker !== Boolean(user.isChecker);
    const mfaRequired = draft.mfaRequired !== Boolean(user.mfaRequired);
    return {
        role,
        status,
        authorities,
        roles,
        direct,
        denied,
        isMaker,
        isChecker,
        mfaRequired,
        changed: role || status || roles || direct || denied || isMaker || isChecker || mfaRequired,
    };
};

/**
 * The PATCH body shared by the inspect dialog and the detail page. The core/edge contract accepts
 * these names; the edge maps `authorities` to the stored `authoritiesMap` and keeps an explicit
 * empty list so every authority can be cleared.
 */
export const userAccessPayload = (
    user: UserAccessSource,
    draft: UserAccessDraft,
    checklist: string[],
    reason: string,
) => {
    const changes = userAccessChanges(user, draft);
    return {
        changes,
        payload: {
            ...(changes.role ? { role: draft.role } : {}),
            ...(changes.status ? { status: draft.status } : {}),
            ...(changes.roles ? { roleIds: draft.roleIds } : {}),
            ...(changes.direct ? { directAuthorities: draft.directAuthorities } : {}),
            ...(changes.denied ? { deniedAuthorities: draft.deniedAuthorities } : {}),
            ...(changes.isMaker ? { isMaker: draft.isMaker } : {}),
            ...(changes.isChecker ? { isChecker: draft.isChecker } : {}),
            ...(changes.mfaRequired ? { mfaRequired: draft.mfaRequired } : {}),
            reason,
            checklist,
            ...(Number.isSafeInteger(user.version) && Number(user.version) > 0 ? { baseVersion: user.version } : {}),
        },
    };
};

export const isAdminRole = (value: string): boolean => (ADMIN_ROLES as readonly string[]).includes(value);
