import { dc } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {PgAutocomplete, PgSwitch, PgTextarea} from "@pg/ui";
import {FormChecklist} from "@pg/ui";
import {FormField} from "@pg/ui";
import {SectionFields} from "@pg/ui";
import {ADMIN_ROLES} from "@/utils/authorities";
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

/**
 * The governed access form shared by the users table's inspect dialog and the full profile page.
 * It only renders the security controls the viewer may manage; the server enforces the same
 * boundaries on every write.
 */
export const UserAccessFields = dc(
    (props: UserAccessFieldsProps, _expose, { emit }) => {
        const { t } = useLocale();
        const update = (patch: Partial<UserAccessDraft>) =>
            emit?.("update:modelValue", { ...props.modelValue, ...patch });
        const updateChecklist = (value: Record<string, boolean>) =>
            emit?.("update:checklist", value);

        return () => (
            <>
                <SectionFields title={t("Role and access")}>
                    <FormField label={t("Role")} sensitiveMakerChecker>
                        <PgAutocomplete
                            items={[...ADMIN_ROLES] as string[]}
                            modelValue={props.modelValue.role}
                            onUpdate:modelValue={(value: string | null) => update({ role: value ?? "OPERATOR" })}
                            disabled={!props.capabilities.manageAccess}
                        />
                    </FormField>
                    <FormField label={t("Status")} sensitiveMakerChecker>
                        <PgAutocomplete
                            items={[...USER_STATUSES] as string[]}
                            modelValue={props.modelValue.status}
                            onUpdate:modelValue={(value: string | null) => update({ status: value ?? "ACTIVE" })}
                            disabled={!props.capabilities.manageAccess}
                        />
                    </FormField>
                    <FormField
                        label={t("Authority keys")}
                        hint={t("Comma-separated keys. Any role or authority change waits for a checker.")}
                        sensitiveMakerChecker
                    >
                        <PgTextarea
                            modelValue={props.modelValue.authorities}
                            onUpdate:modelValue={(value: string) => update({ authorities: value })}
                            disabled={!props.capabilities.manageAccess}
                            placeholder="user:read, user:write, merchant:read"
                            rows={3}
                            autoGrow
                        />
                    </FormField>
                </SectionFields>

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
    },
);

export default UserAccessFields;
