import { dc } from "@/utils/dc";
import { computed, onMounted } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgAutocomplete, PgProviderBadge, PgTextField} from "@pg/ui";
import {SurfaceCard, SurfaceCardText} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {FormField} from "@pg/ui";
import { sandboxMode } from "@/state/sandbox";
import { effectiveProviderClassOptions, loadProviderPolicy } from "@/state/providerPolicy";
import type { WizardDraft } from "./types";

export type WizardStepProps = {
    model: WizardDraft;
    onChange: (draft: WizardDraft) => void;
    onSave?: () => unknown;
    saving?: boolean;
    error?: string | null;
};

const listToString = (list: string[]) => (list ?? []).join(", ");
const stringToList = (value: string) =>
    value
        .split(",")
        .map((entry) => entry.trim())
        .filter((entry) => !!entry);

const gridStyle = {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
    gap: "14px",
} as const;

export const StepIdentity = dc(
    (props: WizardStepProps) => {
        const { t } = useLocale();
        const plane = computed(() => (sandboxMode.value ? "SANDBOX" : "LIVE") as "SANDBOX" | "LIVE");
        onMounted(() => {
            void loadProviderPolicy();
        });
        const providerClassItems = computed(() =>
            effectiveProviderClassOptions(plane.value).map((entry) => ({
                title: `${t(entry.sourceLabelKey)} · ${t(entry.environmentLabelKey)}`,
                value: `${entry.source}|${entry.environment}`,
            })),
        );
        const classification = computed(() => ({
            providerSource: props.model.provider?.providerSource ?? "",
            providerEnvironment: props.model.provider?.providerEnvironment ?? "",
        }));
        const providerValue = computed(() =>
            classification.value.providerSource && classification.value.providerEnvironment
                ? `${classification.value.providerSource}|${classification.value.providerEnvironment}`
                : "",
        );

        const update = (patch: Partial<WizardDraft["identity"]>) => {
            props.onChange({
                ...props.model,
                identity: { ...props.model.identity, ...patch },
            });
        };

        const updateProvider = (patch: Partial<WizardDraft["provider"]>) => {
            props.onChange({
                ...props.model,
                provider: { ...(props.model.provider ?? { providerSource: "", providerEnvironment: "" }), ...patch },
            });
        };

        return () => (
            <SurfaceCard
                title={t("Identity & Basics")}
                v-slots={{
                    headerActions: () => (
                        <StatusBadge status={props.model.identity.verificationState} />
                    ),
                }}
            >
                <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
                    <div style={gridStyle}>
                        <FormField label={t("Gateway Code")} required>
                            <PgTextField
                                modelValue={props.model.identity.code}
                                onUpdate:modelValue={(v: string) => update({ code: v })}
                            />
                        </FormField>
                        <FormField label={t("Gateway")} required>
                            <PgTextField
                                modelValue={props.model.identity.name}
                                onUpdate:modelValue={(v: string) => update({ name: v })}
                            />
                        </FormField>
                        <FormField label={t("Operator")}>
                            <PgTextField
                                modelValue={props.model.identity.operator}
                                onUpdate:modelValue={(v: string) => update({ operator: v })}
                            />
                        </FormField>
                        <FormField label={t("Country")}>
                            <PgTextField
                                modelValue={props.model.identity.country}
                                onUpdate:modelValue={(v: string) => update({ country: v.toUpperCase() })}
                            />
                        </FormField>
                    </div>

                    <FormField label={t("Aliases")} hint="Comma separated">
                        <PgTextField
                            modelValue={listToString(props.model.identity.aliases)}
                            onUpdate:modelValue={(v: string) => update({ aliases: stringToList(v) })}
                        />
                    </FormField>

                    <div style={gridStyle}>
                        <FormField label={t("Kind")}>
                            <PgAutocomplete
                                items={["DIRECT", "AGGREGATOR", "NATIVE_ADAPTER", "INTERNAL"]}
                                modelValue={props.model.identity.kind}
                                onUpdate:modelValue={(v: any) => update({ kind: v })}
                            />
                        </FormField>
                        <FormField label={t("Verification State")}>
                            <PgAutocomplete
                                items={["VERIFIED", "UNVERIFIED"]}
                                modelValue={props.model.identity.verificationState}
                                onUpdate:modelValue={(v: any) => update({ verificationState: v })}
                            />
                        </FormField>
                        <FormField label={t("Risk Class")}>
                            <PgAutocomplete
                                items={["NORMAL", "HIGH_RISK"]}
                                modelValue={props.model.identity.riskClass}
                                onUpdate:modelValue={(v: any) => update({ riskClass: v })}
                            />
                        </FormField>
                    </div>

                    <div style={gridStyle}>
                        <FormField label={t("Provider class")} required>
                            <PgAutocomplete
                                items={providerClassItems.value}
                                modelValue={providerValue.value}
                                disabled={Boolean(props.model.id)}
                                onUpdate:modelValue={(value: string) => {
                                    if (props.model.id) return;
                                    const [source, environment] = String(value ?? "").split("|");
                                    updateProvider({
                                        providerSource: (source as WizardDraft["provider"]["providerSource"]) ?? "",
                                        providerEnvironment: (environment as WizardDraft["provider"]["providerEnvironment"]) ?? "",
                                    });
                                }}
                            />
                        </FormField>
                        <FormField label={t("Provider identity preview")}>
                            <PgProviderBadge
                                providerSource={classification.value.providerSource}
                                providerEnvironment={classification.value.providerEnvironment}
                                executionPlane={plane.value}
                                family={props.model.identity.name || props.model.identity.code}
                                showEnvironment={true}
                                showPlane={true}
                            />
                        </FormField>
                    </div>
                    {providerClassItems.value.length === 0 && (
                        <PgAlert tone="warning" density="compact">
                            {t("No provider classes are available on the current execution plane.")}
                        </PgAlert>
                    )}
                    <PgAlert tone="info" density="compact">
                        {t("Provider source and environment are explicit and cannot be inferred from a name or URL.")}
                    </PgAlert>
                    {props.model.id ? (
                        <PgAlert tone="info" density="compact">
                            {t("Provider classification is immutable after creation.")}
                        </PgAlert>
                    ) : null}
                </SurfaceCardText>
            </SurfaceCard>
        );
    },
    {
        props: ["model", "onChange", "onSave", "saving", "error"],
    },
);

export default StepIdentity;
