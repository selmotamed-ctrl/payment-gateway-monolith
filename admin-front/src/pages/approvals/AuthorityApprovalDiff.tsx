import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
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

const roles = (value: unknown): { id?: string; name: string; slug?: string }[] => {
    if (!Array.isArray(value)) return [];
    return value.flatMap((entry) => {
        if (typeof entry === "string") return [{ name: entry }];
        const role = record(entry);
        const name = role?.name;
        return typeof name === "string" ? [{ id: typeof role?.id === "string" ? role.id : undefined, name, slug: typeof role?.slug === "string" ? role.slug : undefined }] : [];
    });
};

const unique = (values: string[]): string[] => Array.from(new Set(values));

/** Human-readable ACCESS_ROLE / USER approval diff. */
export const AuthorityApprovalDiff = dc((props: { approval: ApprovalDetail | null }) => {
    const { t, current } = useLocale();
    const catalog = ref<AuthorityCatalog | null>(null);
    const error = ref("");

    onMounted(async () => {
        try {
            catalog.value = await authorityCatalog();
        } catch (caught) {
            error.value = caught instanceof Error ? caught.message : String(caught);
        }
    });

    const groups = computed(() =>
        catalog.value
            ? localizeAuthorityCatalog(catalog.value.groups, current.value, t, catalog.value.authorities)
            : [],
    );

    const data = computed(() => {
        const approval = props.approval;
        if (!approval) return null;
        const payload = record(approval.payloadDiff) || {};
        const context = (approval.subjectContext || {}) as Record<string, unknown>;
        if (approval.subjectType === "ACCESS_ROLE") {
            const action = String(payload.action || "UPDATE").toUpperCase();
            const afterRaw = strings(payload.authorities);
            const after = action === "DELETE" ? [] : afterRaw;
            const removed = strings(payload.removedAuthorities);
            const added = strings(payload.addedAuthorities);
            const before =
                action === "CREATE"
                    ? []
                    : action === "DELETE"
                      ? unique([...afterRaw, ...removed])
                      : unique([...afterRaw.filter((key) => !added.includes(key)), ...removed]);
            const governanceChanges: Record<string, unknown> = { action };
            if (payload.name !== undefined) governanceChanges.name = payload.name;
            if (payload.governanceTrack !== undefined) governanceChanges.governanceTrack = payload.governanceTrack;
            if (payload.defaultIsMaker !== undefined) governanceChanges.defaultIsMaker = payload.defaultIsMaker;
            if (payload.defaultIsChecker !== undefined) governanceChanges.defaultIsChecker = payload.defaultIsChecker;
            if (payload.status !== undefined) governanceChanges.status = payload.status;
            return {
                beforeAuthorities: before,
                afterAuthorities: after,
                beforeDenied: [] as string[],
                afterDenied: [] as string[],
                affectedUserCount: Number(payload.affectedUserCount ?? 0),
                governanceChanges,
                rolesBefore: [] as { name: string }[],
                rolesAfter: [] as { name: string }[],
                sodWarnings: Array.isArray(payload.sodWarnings) ? payload.sodWarnings : [],
            };
        }
        const effectiveBefore = strings(payload.effectiveAuthoritiesBefore);
        const effectiveAfter = strings(payload.effectiveAuthoritiesAfter);
        const before = Array.isArray(payload.effectiveAuthoritiesBefore) ? effectiveBefore : keysOf(context.authoritiesMap);
        const direct = payload.directAuthorities !== undefined ? strings(payload.directAuthorities) : strings(context.directAuthorities);
        const denied = payload.deniedAuthorities !== undefined ? strings(payload.deniedAuthorities) : strings(context.deniedAuthorities);
        const afterFromPayload = payload.authoritiesMap !== undefined ? keysOf(payload.authoritiesMap) : null;
        const after =
            afterFromPayload ??
            (Array.isArray(payload.effectiveAuthoritiesAfter)
                ? effectiveAfter
                : unique([...before, ...direct]).filter((key) => !denied.includes(key)));
        const rolesBefore = roles(payload.rolesBefore ?? context.assignedRoles);
        const rolesAfter = roles(payload.rolesAfter ?? context.assignedRoles);
        const governanceChanges: Record<string, unknown> = {};
        for (const key of ["role", "status", "isMaker", "isChecker", "mfaRequired"]) {
            if (payload[key] !== undefined) governanceChanges[key] = payload[key];
        }
        return {
            beforeAuthorities: before,
            afterAuthorities: after,
            beforeDenied: strings(context.deniedAuthorities),
            afterDenied: denied,
            affectedUserCount: 0,
            governanceChanges,
            rolesBefore,
            rolesAfter,
            sodWarnings: Array.isArray(payload.sodWarnings) ? payload.sodWarnings : [],
        };
    });

    return () =>
        error.value ? (
            <PgAlert type="error">{error.value}</PgAlert>
        ) : data.value ? (
            <PgAuthorityDiff
                catalog={groups.value}
                beforeAuthorities={data.value.beforeAuthorities}
                afterAuthorities={data.value.afterAuthorities}
                beforeDenied={data.value.beforeDenied}
                afterDenied={data.value.afterDenied}
                rolesBefore={data.value.rolesBefore}
                rolesAfter={data.value.rolesAfter}
                governanceChanges={data.value.governanceChanges}
                affectedUserCount={data.value.affectedUserCount}
                sodWarnings={data.value.sodWarnings}
                title={props.approval?.subjectType === "ACCESS_ROLE" ? t("Role") : t("Authorities")}
            />
        ) : null;
}, { props: { approval: { type: Object, default: null } }, rerender: true });

export default AuthorityApprovalDiff;
