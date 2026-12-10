import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {
    PgAlert,
    PgAutocomplete,
    PgAuthorityMatrix,
    PgAuthorityDiff,
    PgSwitch,
    FormChecklist,
    FormField,
    SectionFields,
} from "@pg/ui";
import { ADMIN_ROLES } from "@/utils/authorities";
import { authorityCatalog, loadRoles, type AuthorityCatalog, type Role } from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";
import {
    USER_EDIT_CHECKS,
    USER_STATUSES,
    type UserAccessCapabilities,
    type UserAccessDraft,
} from "./userAccess";

type UserAccessFieldsProps = {
    modelValue: UserAccessDraft;
    capabilities: UserAccessCapabilities;
    checklist: Record<string, boolean>;
    showChecklists: boolean;
    checklistComplete: boolean;
    incompleteMessage: string;
};

const sodFor = (keys: string[], rules: AuthorityCatalog["sodRules"]) => {
    const has = (key: string) => keys.includes(key);
    const any = (list: string[]) => list.some(has);
    const warnings: any[] = [];
    const push = (code: string, authorities: string[]) => {
        const rule = rules.find((entry) => entry.code === code);
        if (rule) {
            warnings.push({
                code: rule.code,
                severity: rule.severity === "danger" ? "danger" : "warning",
                title: rule.title,
                description: rule.description,
                authorities,
            });
        }
    };
    if (any(["finance:write", "commission:write", "reconciliation:write"]) && has("approval:check")) {
        push("SOD_FINANCE_MAKER_CHECKER", ["finance:write", "commission:write", "reconciliation:write", "approval:check"]);
    }
    if (has("aml:write") && (has("aml:release") || has("report:approve"))) {
        push("SOD_AML_INVESTIGATOR_MLRO", ["aml:write", "aml:release", "report:approve"]);
    }
    if (has("security:write") && has("system:storage:legal-hold")) {
        push("SOD_SECURITY_LEGAL_HOLD", ["security:write", "system:storage:legal-hold"]);
    }
    if (has("*")) push("SOD_WILDCARD_GRANT", ["*"]);
    return warnings;
};

/**
 * The governed access form shared by the users table's inspect drawer and the full profile page.
 * It only renders the security controls the viewer may manage; the server enforces the same
 * boundaries on every write.
 */
export const UserAccessFields = dc(
    (props: UserAccessFieldsProps, _expose, { emit }) => {
        const { t, current } = useLocale();
        const catalog = ref<AuthorityCatalog | null>(null);
        const roles = ref<Role[]>([]);
        const loading = ref(true);
        const loadError = ref("");

        onMounted(async () => {
            try {
                const [catalogData, roleList] = await Promise.all([authorityCatalog(), loadRoles()]);
                catalog.value = catalogData;
                roles.value = roleList;
            } catch (error) {
                loadError.value = error instanceof Error ? error.message : String(error);
            } finally {
                loading.value = false;
            }
        });

        const update = (patch: Partial<UserAccessDraft>) =>
            emit?.("update:modelValue", { ...props.modelValue, ...patch });
        const updateChecklist = (value: Record<string, boolean>) =>
            emit?.("update:checklist", value);
        const canAssign = computed(() => Boolean(props.capabilities.manageAccess || props.capabilities.assignRoles));
        const canManageProfile = computed(() => Boolean(props.capabilities.manageAccess));

        const selectedRoles = computed(() =>
            roles.value.filter(
                (role) => role.status !== "ARCHIVED" && (props.modelValue.roleIds || []).includes(role.id),
            ),
        );
        const assignableRoles = computed(() => roles.value.filter((role) => role.status !== "ARCHIVED"));
        const inherited = computed<Record<string, { roleId: string; roleName: string }[]>>(() => {
            const map: Record<string, { roleId: string; roleName: string }[]> = {};
            for (const role of selectedRoles.value) {
                for (const key of role.authorityKeys || []) {
                    map[key] = [...(map[key] || []), { roleId: role.id, roleName: role.name }];
                }
            }
            return map;
        });
        const inheritedKeys = computed(() => Object.keys(inherited.value));
        const effective = computed(() => {
            const keys = new Set<string>();
            for (const key of inheritedKeys.value) {
                if (!(props.modelValue.deniedAuthorities || []).includes(key)) keys.add(key);
            }
            for (const key of props.modelValue.directAuthorities || []) {
                if (!(props.modelValue.deniedAuthorities || []).includes(key)) keys.add(key);
            }
            return Array.from(keys).sort();
        });
        const groups = computed(() =>
            catalog.value
                ? localizeAuthorityCatalog(catalog.value.groups, current.value, t, catalog.value.authorities)
                : [],
        );
        const sodWarnings = computed(() => sodFor(effective.value, catalog.value?.sodRules || []));
        const governanceChanges = computed(() => {
            const draft = props.modelValue;
            const changes: Record<string, unknown> = {};
            if (draft.baselineRole === undefined || draft.baselineRole !== draft.role) changes.governanceTrack = draft.role;
            if (draft.baselineStatus === undefined || draft.baselineStatus !== draft.status) changes.status = draft.status;
            if (draft.baselineIsMaker === undefined || draft.baselineIsMaker !== draft.isMaker) changes.isMaker = draft.isMaker;
            if (draft.baselineIsChecker === undefined || draft.baselineIsChecker !== draft.isChecker) changes.isChecker = draft.isChecker;
            if (draft.baselineMfaRequired === undefined || draft.baselineMfaRequired !== draft.mfaRequired) changes.mfaRequired = draft.mfaRequired;
            return changes;
        });

        const roleItems = computed(() =>
            assignableRoles.value.map((role) => ({
                title: `${role.name}${role.authorityCount ? ` · ${role.authorityCount}` : ""}`,
                value: role.id,
                subtitle: role.slug,
            })),
        );

        return () => (
            <>
                <SectionFields title={t("Roles and access")}>
                    <FormField
                        label={t("Assigned roles")}
                        hint={t("Composable access roles. A user may hold several; direct overrides refine the result.")}
                        sensitiveMakerChecker
                    >
                        <PgAutocomplete
                            multiple
                            items={roleItems.value}
                            modelValue={props.modelValue.roleIds}
                            onUpdate:modelValue={(value: string[]) => update({ roleIds: value || [] })}
                            disabled={!canAssign.value || loading.value}
                        />
                    </FormField>
                    <FormField
                        label={t("Governance track")}
                        hint={t("Determines domain checker eligibility (FINANCE, MLRO, COMPLIANCE, SECURITY_ADMIN, …) and AML confidentiality.")}
                        sensitiveMakerChecker
                    >
                        <PgAutocomplete
                            items={[...ADMIN_ROLES] as string[]}
                            modelValue={props.modelValue.role}
                            onUpdate:modelValue={(value: string | null) => update({ role: value ?? "OPERATOR" })}
                            disabled={!canManageProfile.value}
                        />
                    </FormField>
                    <FormField label={t("Status")} sensitiveMakerChecker>
                        <PgAutocomplete
                            items={[...USER_STATUSES] as string[]}
                            modelValue={props.modelValue.status}
                            onUpdate:modelValue={(value: string | null) => update({ status: value ?? "ACTIVE" })}
                            disabled={!canManageProfile.value}
                        />
                    </FormField>
                </SectionFields>

                {loadError.value ? <PgAlert type="error">{loadError.value}</PgAlert> : null}

                <FormField
                    label={t("Direct authority overrides")}
                    hint={t("Inherited permissions come from the assigned roles. Direct grants add; deny overrides subtract without cloning a whole role.")}
                    sensitiveMakerChecker
                >
                    <PgAuthorityMatrix
                        catalog={groups.value}
                        mode="user"
                        modelValue={props.modelValue.directAuthorities || []}
                        onUpdate:modelValue={(value: string[]) => update({ directAuthorities: value || [] })}
                        denied={props.modelValue.deniedAuthorities || []}
                        onUpdate:denied={(value: string[]) => update({ deniedAuthorities: value || [] })}
                        inherited={inherited.value}
                        baseline={props.modelValue.directAuthorities || []}
                        baselineDenied={props.modelValue.deniedAuthorities || []}
                        grantableKeys={catalog.value?.grantableKeys}
                        sodWarnings={sodWarnings.value}
                        disabled={!canAssign.value || loading.value}
                        density="compact"
                    />
                </FormField>

                <PgAuthorityDiff
                    catalog={groups.value}
                    beforeAuthorities={props.modelValue.baselineAuthorities || inheritedKeys.value}
                    afterAuthorities={effective.value}
                    beforeDenied={props.modelValue.baselineDeniedAuthorities || []}
                    afterDenied={props.modelValue.deniedAuthorities || []}
                    governanceChanges={governanceChanges.value}
                    sodWarnings={sodWarnings.value}
                    title={t("Change review")}
                />

                {props.capabilities.manageSecurity && (
                    <SectionFields title={t("Security controls")}>
                        <FormField
                            label={t("Require MFA")}
                            hint={t("Disabling MFA is a loosening change and needs a different checker. Enabling it applies immediately.")}
                        >
                            <PgSwitch
                                color="primary"
                                density="compact"
                                hideDetails
                                modelValue={props.modelValue.mfaRequired}
                                onUpdate:modelValue={(value: boolean | null) => update({ mfaRequired: value === true })}
                            />
                        </FormField>
                        <FormField
                            label={t("Maker")}
                            hint={t("Maker and checker flags define who may propose and approve sensitive changes.")}
                            sensitiveMakerChecker
                        >
                            <PgSwitch
                                color="primary"
                                density="compact"
                                hideDetails
                                modelValue={props.modelValue.isMaker}
                                onUpdate:modelValue={(value: boolean | null) => update({ isMaker: value === true })}
                            />
                        </FormField>
                        <FormField label={t("Checker")} sensitiveMakerChecker>
                            <PgSwitch
                                color="primary"
                                density="compact"
                                hideDetails
                                modelValue={props.modelValue.isChecker}
                                onUpdate:modelValue={(value: boolean | null) => update({ isChecker: value === true })}
                            />
                        </FormField>
                    </SectionFields>
                )}

                <FormChecklist
                    checks={[...USER_EDIT_CHECKS]}
                    modelValue={props.checklist}
                    onUpdate:modelValue={updateChecklist}
                    show={props.showChecklists}
                    title={t("Access change checklist")}
                    complete={props.checklistComplete}
                    incompleteMessage={props.incompleteMessage}
                />
            </>
        );
    },
    {
        props: {
            modelValue: { type: Object, required: true },
            capabilities: { type: Object, required: true },
            checklist: { type: Object, default: () => ({}) },
            showChecklists: { type: Boolean, default: true },
            checklistComplete: { type: Boolean, default: true },
            incompleteMessage: { type: String, default: "" },
        },
        emits: ["update:modelValue", "update:checklist"],
        rerender: true,
    },
);

export default UserAccessFields;
