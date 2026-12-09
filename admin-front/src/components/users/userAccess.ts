import { ADMIN_ROLES } from "@/utils/authorities";

/** Editable governed fields of a staff user. */
export type UserAccessDraft = {
    role: string;
    status: string;
    authorities: string;
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
};

export type UserAccessCapabilities = {
    manageAccess: boolean;
    manageSecurity: boolean;
    viewSecurity: boolean;
    viewApprovals: boolean;
};

export type UserAccessSource = {
    role: string;
    status: string;
    authoritiesMap: unknown;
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
    return {
        manageAccess: wildcard || holds(map, "user:write") || holds(map, "security:write"),
        manageSecurity: wildcard || holds(map, "security:write"),
        viewSecurity,
        viewApprovals: viewSecurity || wildcard || holds(map, "approval:read"),
    };
};

export const buildUserAccessDraft = (user: UserAccessSource): UserAccessDraft => ({
    role: user.role,
    status: user.status,
    authorities: authorityKeys(user.authoritiesMap).join(", "),
    isMaker: Boolean(user.isMaker),
    isChecker: Boolean(user.isChecker),
    mfaRequired: Boolean(user.mfaRequired),
});

export type UserAccessChanges = {
    role: boolean;
    status: boolean;
    authorities: boolean;
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
    changed: boolean;
};

export const userAccessChanges = (user: UserAccessSource, draft: UserAccessDraft): UserAccessChanges => {
    const nextAuthorities = parseAuthorities(draft.authorities);
    const role = draft.role !== user.role;
    const status = draft.status !== user.status;
    const authorities =
        nextAuthorities.slice().sort().join("|") !== authorityKeys(user.authoritiesMap).slice().sort().join("|");
    const isMaker = draft.isMaker !== Boolean(user.isMaker);
    const isChecker = draft.isChecker !== Boolean(user.isChecker);
    const mfaRequired = draft.mfaRequired !== Boolean(user.mfaRequired);
    return {
        role,
        status,
        authorities,
        isMaker,
        isChecker,
        mfaRequired,
        changed: role || status || authorities || isMaker || isChecker || mfaRequired,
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
            ...(changes.authorities ? { authorities: authorityRecord(parseAuthorities(draft.authorities)) } : {}),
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
