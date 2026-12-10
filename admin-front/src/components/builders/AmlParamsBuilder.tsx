import { ref, type PropType, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import {PgAutocomplete, PgTextField} from "@pg/ui";
import { useLocale } from "@/utils/vael-compat";
import {FormField} from "@pg/ui";
import { ChipListInput } from "./ChipListInput";
import { KeyValueSummary, type KeyValueItem } from "./KeyValueSummary";
import { AML_PARAM_ERROR_MESSAGES } from "./messages";
import {
    AML_PARAM_FIELDS,
    joinDuration,
    splitDuration,
    summarizeAmlParams,
    summarizeAmlScope,
    validateAmlParams,
    type AmlParamField,
    type AmlParamSummary,
    type AmlParamsState,
    type AmlRuleType,
    type DurationUnit,
} from "./model/amlRules";

const DURATION_UNITS: { value: DurationUnit; label: string }[] = [
    { value: "days", label: "Days" },
    { value: "hours", label: "Hours" },
    { value: "minutes", label: "Minutes" },
    { value: "seconds", label: "Seconds" },
];

const UNIT_ONE: Record<DurationUnit, string> = { days: "day", hours: "hour", minutes: "minute", seconds: "second" };
const UNIT_MANY: Record<DurationUnit, string> = { days: "days", hours: "hours", minutes: "minutes", seconds: "seconds" };

/** `86400` -> `1 day`, `7200` -> `2 hours` (translated). */
export const durationText = (seconds: number, translate: (key: string) => string): string => {
    const { value, unit } = splitDuration(seconds);
    return `${value} ${translate(value === 1 ? UNIT_ONE[unit] : UNIT_MANY[unit])}`;
};

/** Category-aware parameter form of an AML rule: the fields that the rule type really reads. */
export const AmlParamsBuilder = defineComponent({
    name: "AmlParamsBuilder",
    props: {
        ruleType: { type: String as PropType<AmlRuleType>, required: true },
        modelValue: { type: Object as PropType<AmlParamsState>, required: true },
    },
    emits: ["update:modelValue"],
    // Selects and chip lists bump `renderVersion`; text typing never does, so focus survives.
    rerender: true,
    setup(props, { emit }) {
        const { t } = useLocale();
        const renderVersion = ref(0);
        // Local plain draft: reading the reactive parent form inside the field map re-rendered the
        // block on every keystroke and recreated the input.
        const draft: AmlParamsState = { ...props.modelValue, form: { ...props.modelValue.form } };
        // Kinds whose visible value is the native input itself. Selects and chip lists need a
        // structural re-render; the window unit change forces one explicitly.
        const textKinds = new Set(["text", "currency", "money", "integer", "number", "window"]);
        const setValue = (key: string, value: string | string[], force = false) => {
            draft.form[key] = value;
            const field = AML_PARAM_FIELDS[props.ruleType].find((entry) => entry.key === key);
            if (force || !textKinds.has(field?.kind ?? "text")) renderVersion.value += 1;
            emit("update:modelValue", { ...draft, form: { ...draft.form } });
        };

        const control = (field: AmlParamField): VNodeChild => {
            const value = draft.form[field.key];
            const text = typeof value === "string" ? value : "";
            switch (field.kind) {
                case "select":
                    return (
                        <PgAutocomplete
                            modelValue={text || null}
                            onUpdate:modelValue={(next: string | null) => setValue(field.key, next ?? "")}
                            items={(field.options ?? []).map((option) => ({ title: option.charAt(0) + option.slice(1).toLowerCase().replaceAll("_", " "), value: option }))}
                            density="compact"
                            hideDetails
                        />
                    );
                case "strings":
                    return (
                        <div>
                            <ChipListInput
                                modelValue={(value as string[]) ?? []}
                                onUpdate:modelValue={(next: (string | number)[]) => setValue(field.key, next.map(String))}
                                normalize={field.uppercase ? (entry: string) => entry.toUpperCase() : undefined}
                                isInvalid={field.entryPattern ? (entry: string) => !field.entryPattern!.test(entry) : undefined}
                                ariaLabel={t(field.label)}
                            />
                        </div>
                    );
                case "window": {
                    const seconds = Number(text);
                    const split = text.trim() !== "" && Number.isInteger(seconds) && seconds > 0 ? splitDuration(seconds) : { value: Number.NaN, unit: "days" as DurationUnit };
                    const unit = split.unit;
                    return (
                        <div style={{ display: "flex", gap: "8px", alignItems: "flex-start" }}>
                            <PgTextField
                                type="number"
                                modelValue={Number.isNaN(split.value) ? "" : String(split.value)}
                                onUpdate:modelValue={(next: string) => {
                                    const parsed = Number(next);
                                    setValue(field.key, next.trim() !== "" && Number.isFinite(parsed) && parsed > 0 ? String(joinDuration(parsed, unit)) : "");
                                }}
                                density="compact"
                                hideDetails
                                style={{ flex: 1, minInlineSize: 0 }}
                            />
                            <PgAutocomplete
                                modelValue={unit}
                                onUpdate:modelValue={(next: DurationUnit) => {
                                    const current = Number.isNaN(split.value) ? 1 : split.value;
                                    setValue(field.key, String(joinDuration(current, next)), true);
                                }}
                                items={DURATION_UNITS.map((entry) => ({ title: t(entry.label), value: entry.value }))}
                                density="compact"
                                hideDetails
                                style={{ flex: "0 0 130px" }}
                            />
                        </div>
                    );
                }
                case "currency":
                    return <PgTextField modelValue={text} onUpdate:modelValue={(next: string) => setValue(field.key, next.toUpperCase())} density="compact" hideDetails />;
                default:
                    return <PgTextField modelValue={text} onUpdate:modelValue={(next: string) => setValue(field.key, next)} density="compact" hideDetails />;
            }
        };

        return (): VNodeChild => {
            const errors = validateAmlParams(props.ruleType, draft.form);
            const extras = draft.extras;
            return (
                <div style={{ display: "flex", flexDirection: "column", gap: "12px", minInlineSize: 0 }}>
                    {renderVersion.value >= 0 ? AML_PARAM_FIELDS[props.ruleType].map((field) => {
                        const found = errors.find((entry) => entry.field === field.key);
                        const message = found ? `${t(AML_PARAM_ERROR_MESSAGES[found.code])}${found.value ? ` (${found.value})` : ""}` : "";
                        return (
                            <FormField key={`${props.ruleType}-${field.key}`} label={t(field.label)} hint={field.hint ? t(field.hint) : ""} error={message} required={field.required === true}>
                                <div>{control(field)}</div>
                            </FormField>
                        );
                    }) : null}
                    {Object.keys(extras).length > 0 && (
                        <div style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                            <span style={{ fontSize: "13px", fontWeight: 500 }}>{t("Other parameters (kept as they are)")}</span>
                            <KeyValueSummary value={extras} compact />
                        </div>
                    )}
                </div>
            );
        };
    },
});

const paramItems = (rows: AmlParamSummary[], translate: (key: string) => string): KeyValueItem[] =>
    rows.map((row) => ({
        label: translate(row.label),
        ...(row.list ? { list: row.list } : row.seconds !== undefined ? { text: durationText(row.seconds, translate) } : { text: row.text ?? "—" }),
    }));

/** Human summary of a rule's params (labelled rows, formatted money / windows / lists). */
export const AmlParamsSummary = defineComponent({
    name: "AmlParamsSummary",
    props: {
        ruleType: { type: String, required: true },
        params: { type: null as unknown as PropType<unknown> },
        compact: { type: Boolean, default: false },
        maxRows: { type: Number, default: 0 },
    },
    setup(props) {
        const { t } = useLocale();
        return (): VNodeChild => (
            <KeyValueSummary
                items={paramItems(summarizeAmlParams(props.ruleType, props.params), t)}
                compact={props.compact}
                maxRows={props.maxRows}
                emptyLabel={t("No parameters.")}
            />
        );
    },
});

/** Human summary of a rule's scope. An empty scope applies to every merchant and rail. */
export const AmlScopeSummary = defineComponent({
    name: "AmlScopeSummary",
    props: {
        scope: { type: null as unknown as PropType<unknown> },
    },
    setup(props) {
        const { t } = useLocale();
        return (): VNodeChild => (
            <KeyValueSummary items={paramItems(summarizeAmlScope(props.scope), t)} emptyLabel={t("All merchants and rails.")} />
        );
    },
});
