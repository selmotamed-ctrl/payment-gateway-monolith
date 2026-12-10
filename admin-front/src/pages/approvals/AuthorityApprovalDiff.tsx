import { dc } from "@/utils/dc";
import { onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { PgAlert, PgAuthorityDiff } from "@pg/ui";
import { authorityCatalog, loadRoles, type AuthorityCatalog, type Role } from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";
import type { ApprovalDetail } from "./types";

const record = (value: unknown): Record<string, unknown> | null =>
    value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null;

const keysOf = (value: unknown): string[] => {
    if (Array.isArray(value)) return value.filter((entry): entry is string => typeof entry === "string");
    const map = record(value);
    if (!map) return [];
    const out: string[] = [];
    for (const [key, entry] of Object.entries(map)) {
        if (entry === true) out.push(key);
        else if (Array.isArray(entry)) for (const value of entry) if (typeof value === "string") out.push(key.includes(":") ? key : `${key}:${value}`);
    }
    return out;
};

const strings = (value: unknown): string[] =>
    Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === "string") : [];

/** Human-readable ACCESS_ROLE / USER approval diff. */
export const AuthorityApprovalDiff = dc((props: { approval: ApprovalDetail | null }) => {
    const { t, current } = useLocale();
    const catalog = ref<AuthorityCatalog | null>(null);
    const groups = ref<any[]>([]);
    const roles = ref<Role[]>([]);
    const error = ref("");

    onMounted(async () => {
        try {
            const [catalogData, roleList] = await Promise.all([authorityCatalog(), loadRoles()]);
            catalog.value = catalogData;
            roles.value = roleList;
            groups.value = localizeAuthorityCatalog(catalogData.groups, current.value, t, catalogData.authorities);
        } catch (caught) {
            error.value = caught instanceof Error ? caught.message : String(caught);
        }
    });

    const build = () => {
        const approval = props.approval;
        if (!approval) return null;
        const payload = record(approval.payloadDiff) || {};
        const context = (approval.subjectContext || {}) as Record<string, unknown>;
        if (approval.subjectType === "ACCESS_ROLE") {
            const action = String(payload.action || "").toUpperCase();
            const removed = strings(payload.removedAuthorities);
            const added = strings(payload.addedAuthorities);
            const afterRaw = strings(payload.authorities);
            const after = action === "DELETE" ? [] : afterRaw;
            const before =
                action === "DELETE"
                    ? Array.from(new Set([...afterRaw, ...removed]))
                    : Array.from(new Set([...afterRaw.filter((key) => !added.includes(key)), ...removed]));
            return {
                beforeAuthorities: before,
                afterAuthorities: after,
                affectedUserCount: Number(payload.affectedUserCount ?? 0),
                governanceChanges: {
                    name: payload.name,
                    governanceTrack: payload.governanceTrack,
                    defaultIsMaker: payload.defaultIsMaker,
                    defaultIsChecker: payload.defaultIsChecker,
                    status: payload.status,
                    action: payload.action,
                },
                rolesBefore: [],
                rolesAfter: [],
            };
        }
        const before = keysOf(context.authoritiesMap);
        const beforeDenied = strings(context.deniedAuthorities);
        const beforeDirect = strings(context.directAuthorities);
        const contextRolesRaw = Array.isArray(context.assignedRoles)
            ? (context.assignedRoles as Array<Record<string, unknown>>)
            : [];
        const rolesBefore = contextRolesRaw.map((entry) => ({
            id: typeof entry.id === "string" ? entry.id : undefined,
            slug: typeof entry.slug === "string" ? entry.slug : undefined,
            name: typeof entry.name === "string" ? entry.name : String(entry.slug ?? entry.id ?? ""),
        }));
        const beforeRoleIds = rolesBefore.map((entry) => entry.id).filter((id): id is string => Boolean(id));
        const hasRoleIds = payload.roleIds !== undefined;
        const afterRoleIds = hasRoleIds ? strings(payload.roleIds) : beforeRoleIds;
        const roleById = new Map(roles.value.map((role) => [role.id, role]));
        const resolvedAfterRoles = afterRoleIds
            .map((id) => {
                const found = roleById.get(id) ?? rolesBefore.find((entry) => entry.id === id);
                return found ? { id, slug: found.slug, name: found.name } : { id, name: id };
            });

        const direct = payload.directAuthorities !== undefined ? strings(payload.directAuthorities) : beforeDirect;
        const denied = payload.deniedAuthorities !== undefined ? strings(payload.deniedAuthorities) : beforeDenied;
        const afterFromPayload = payload.authoritiesMap !== undefined ? keysOf(payload.authoritiesMap) : null;
        let after: string[];
        if (afterFromPayload !== null) {
            after = afterFromPayload;
        } else if (hasRoleIds && roles.value.length > 0) {
            const fromRoles = afterRoleIds.flatMap((id) => roleById.get(id)?.authorityKeys || []);
            after = Array.from(new Set([...fromRoles, ...direct])).filter((key) => !denied.includes(key));
        } else {
            after = Array.from(new Set([...before, ...direct])).filter((key) => !denied.includes(key));
        }
        return {
            beforeAuthorities: before,
            afterAuthorities: after,
            beforeDenied,
            afterDenied: denied,
            affectedUserCount: 0,
            governanceChanges: {
                role: payload.role,
                status: payload.status,
                isMaker: payload.isMaker,
                isChecker: payload.isChecker,
                mfaRequired: payload.mfaRequired,
            },
            rolesBefore,
            rolesAfter: resolvedAfterRoles,
        };
    };

    return () => {
        const data = build();
        return error.value ? (
            <PgAlert type="error">{error.value}</PgAlert>
        ) : data ? (
            <PgAuthorityDiff
                catalog={groups.value}
                beforeAuthorities={data.beforeAuthorities}
                afterAuthorities={data.afterAuthorities}
                beforeDenied={(data as any).beforeDenied || []}
                afterDenied={(data as any).afterDenied || []}
                rolesBefore={data.rolesBefore}
                rolesAfter={data.rolesAfter}
                governanceChanges={data.governanceChanges}
                affectedUserCount={data.affectedUserCount}
                title={props.approval?.subjectType === "ACCESS_ROLE" ? t("Role") : t("Authorities")}
            />
        ) : null;
    };
}, { props: { approval: { type: Object, default: null } }, rerender: true });

export default AuthorityApprovalDiff;
