import { dc } from "@/utils/dc";
import { onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { PgAlert, PgAuthorityDiff } from "@pg/ui";
import { authorityCatalog, type AuthorityCatalog } from "@/api/roles";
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
    const error = ref("");

    onMounted(async () => {
        try {
            catalog.value = await authorityCatalog();
            groups.value = localizeAuthorityCatalog(catalog.value.groups, current.value, t, catalog.value.authorities);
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
            const after = strings(payload.authorities);
            const removed = strings(payload.removedAuthorities);
            const added = strings(payload.addedAuthorities);
            const before = Array.from(new Set([...after.filter((key) => !added.includes(key)), ...removed]));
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
        const direct = payload.directAuthorities !== undefined ? strings(payload.directAuthorities) : beforeDirect;
        const denied = payload.deniedAuthorities !== undefined ? strings(payload.deniedAuthorities) : beforeDenied;
        const roleIds = payload.roleIds !== undefined ? strings(payload.roleIds) : undefined;
        const afterFromPayload = payload.authoritiesMap !== undefined ? keysOf(payload.authoritiesMap) : null;
        const after = afterFromPayload ?? Array.from(new Set([...before, ...direct])).filter((key) => !denied.includes(key));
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
                assignedRoleCount: roleIds?.length,
            },
            rolesBefore: [],
            rolesAfter: [],
        };
    };

    const data = build();

    return () =>
        error.value ? (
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
}, { props: { approval: { type: Object, default: null } }, rerender: true });

export default AuthorityApprovalDiff;
