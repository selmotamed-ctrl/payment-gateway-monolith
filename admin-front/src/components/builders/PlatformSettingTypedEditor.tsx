import { ref, type PropType, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import {PgButton, PgAutocomplete, PgSwitch, PgTextField, PgTextarea} from "@pg/ui";
import { useLocale } from "@/utils/vael-compat";
import {FormField} from "@pg/ui";
import { ChipListInput } from "./ChipListInput";
import { StructuredValueEditor } from "./StructuredValueEditor";
import { SETTING_ERROR_MESSAGES } from "./messages";
import {
    selectOptions,
    validateSettingForm,
    type JsonObject,
    type SettingFieldDef,
    type SettingFieldGroup,
    type SettingForm,
    type SettingNamespaceDef,
} from "./model/index";

const humanizeOption = (value: string): string =>
    value.toLowerCase().split("_").map((word) => word.charAt(0).toUpperCase() + word.slice(1)).join(" ");

const cloneJsonObject = (value: JsonObject | null | undefined): JsonObject =>
    value ? (JSON.parse(JSON.stringify(value)) as JsonObject) : {};

const GROUP_ORDER: SettingFieldGroup[] = ["General", "Communication", "Identity", "Sampling", "Thresholds", "Recovery", "Canary", "Overrides", "Contact", "Content", "Stored note"];

/**
 * Typed editor of one platform-setting namespace (see `model/settingsSchemas.ts`): one labelled
 * control per declared field, grouped for long policies, then every key the namespace does not
 * declare as an editable structured tree, so saving never drops an unknown key. An unknown
 * namespace (`def === null`) is edited entirely through the structured tree.
 */
export const PlatformSettingTypedEditor = defineComponent({
    name: "PlatformSettingTypedEditor",
    props: {
        def: { type: Object as PropType<SettingNamespaceDef | null>, default: null },
        modelValue: { type: Object as PropType<SettingForm>, required: true },
        /** Optional field filter from the drawer. */
        query: { type: String, default: "" },
        readOnly: { type: Boolean, default: false },
    },
    emits: ["update:modelValue"],
    // Structural controls bump `renderVersion`; text fields never do, so typing keeps focus.
    rerender: true,
    setup(props, { emit }) {
        const { t } = useLocale();
        const newCategory = ref("");
        const renderVersion = ref(0);
        // The editor owns a private, non-reactive draft. The drawer's form object is reactive;
        // reading it inside the returned field map makes Vapor re-evaluate that block on every
        // keystroke, recreating the input and dropping focus. The drawer remounts this component
        // with a new `key` when the setting or a reset changes, so the draft is refreshed there.
        const draft: SettingForm = {
            values: { ...props.modelValue.values },
            keys: { ...props.modelValue.keys },
            originals: { ...props.modelValue.originals },
            extras: cloneJsonObject(props.modelValue.extras),
        };

        const emitDraft = () =>
            emit("update:modelValue", {
                values: { ...draft.values },
                keys: draft.keys,
                originals: draft.originals,
                extras: draft.extras,
            } as SettingForm);
        // Text entry must not re-render (that recreates the input and drops focus). Controls
        // whose visible state comes from the model (switch, select, chips, tree) do need one.
        const textKinds = new Set(["text", "longtext", "secret", "integer"]);
        const bumpFor = (key: string) => {
            const kind = props.def?.fields.find((field) => field.key === key)?.kind ?? "text";
            if (!textKinds.has(kind)) renderVersion.value += 1;
        };
        const setValue = (key: string, value: unknown) => {
            draft.values[key] = value;
            bumpFor(key);
            emitDraft();
        };
        const setExtras = (extras: unknown) => {
            draft.extras = (extras && typeof extras === "object" && !Array.isArray(extras) ? extras : {}) as JsonObject;
            emitDraft();
        };

        const optionHint = (field: SettingFieldDef, value: unknown): string => {
            if (field.kind !== "select" || typeof value !== "string") return "";
            const hint = field.optionHints?.[value];
            return hint ? t(hint) : "";
        };

        const control = (field: SettingFieldDef, errorText: string): VNodeChild => {
            const value = draft.values[field.key];
            switch (field.kind) {
                case "boolean":
                    return (
                        <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                            <PgSwitch
                                modelValue={value === true}
                                onUpdate:modelValue={(next: boolean | null) => setValue(field.key, next === true)}
                                color="primary"
                                density="compact"
                                hideDetails
                                disabled={props.readOnly}
                            />
                            <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{value === true ? t("On") : t("Off")}</span>
                        </div>
                    );
                case "select":
                    return (
                        <div style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                            <PgAutocomplete
                                modelValue={typeof value === "string" && value ? value : null}
                                onUpdate:modelValue={(next: string | null) => setValue(field.key, next ?? "")}
                                items={selectOptions(field, draft.originals[field.key]).map((option) => ({ title: humanizeOption(option), value: option }))}
                                clearable={!field.required && !props.readOnly}
                                density="compact"
                                hideDetails
                                disabled={props.readOnly}
                            />
                            {optionHint(field, value) && <span style={{ fontSize: "11.5px", color: "var(--pg-ink-faint)", lineHeight: 1.4 }}>{optionHint(field, value)}</span>}
                        </div>
                    );
                case "strings":
                    return (
                        <div>
                            <ChipListInput
                                modelValue={(value as string[]) ?? []}
                                onUpdate:modelValue={(next: (string | number)[]) => setValue(field.key, next.map(String))}
                                normalize={field.uppercase ? (entry: string) => entry.toUpperCase() : undefined}
                                ariaLabel={t(field.label)}
                                disabled={props.readOnly}
                            />
                        </div>
                    );
                case "stringListMap": {
                    const map = (value as Record<string, string[]>) ?? {};
                    return (
                        <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                            {Object.entries(map).map(([name, list]) => (
                                <div key={name} style={{ display: "flex", flexDirection: "column", gap: "4px", padding: "8px 10px", borderRadius: "var(--pg-radius-sm)", border: "1px solid var(--pg-border-subtle)" }}>
                                    <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px" }}>
                                        <strong dir="auto" style={{ fontSize: "12.5px" }}>{name}</strong>
                                        {!props.readOnly && (
                                            <PgButton
                                                icon="mdi-delete-outline"
                                                variant="text"
                                                size="small"
                                                color="error"
                                                aria-label={`${t("Remove")} ${name}`}
                                                onClick={() => {
                                                    const { [name]: _removed, ...rest } = map;
                                                    setValue(field.key, rest);
                                                }}
                                            />
                                        )}
                                    </div>
                                    <ChipListInput
                                        modelValue={list}
                                        onUpdate:modelValue={(next: (string | number)[]) => setValue(field.key, { ...map, [name]: next.map(String) })}
                                        normalize={field.uppercase ? (entry: string) => entry.toUpperCase() : undefined}
                                        ariaLabel={`${t(field.label)} · ${name}`}
                                        disabled={props.readOnly}
                                    />
                                </div>
                            ))}
                            {!props.readOnly && (
                                <div style={{ display: "flex", gap: "6px", alignItems: "flex-start" }}>
                                    <PgTextField
                                        modelValue={newCategory.value}
                                        onUpdate:modelValue={(next: string) => (newCategory.value = next)}
                                        placeholder={t("New category name")}
                                        aria-label={t("New category name")}
                                        density="compact"
                                        hideDetails
                                        style={{ flex: 1, minInlineSize: 0 }}
                                    />
                                    <PgButton
                                        variant="tonal"
                                        size="small"
                                        prependIcon="mdi-plus"
                                        onClick={() => {
                                            const name = newCategory.value.trim();
                                            if (!name || name in map) return;
                                            setValue(field.key, { ...map, [name]: [] });
                                            newCategory.value = "";
                                        }}
                                    >
                                        {t("Add category")}
                                    </PgButton>
                                </div>
                            )}
                        </div>
                    );
                }
                case "tree":
                    return <StructuredValueEditor modelValue={value} onUpdate:modelValue={(next: unknown) => setValue(field.key, next)} ariaLabel={t(field.label)} lockStructure={props.readOnly} />;
                case "longtext":
                    return <PgTextarea modelValue={typeof value === "string" ? value : ""} onUpdate:modelValue={(next: string) => setValue(field.key, next)} rows={2} autoGrow density="compact" hideDetails readonly={props.readOnly} />;
                case "secret": {
                    const stored = value === "••••";
                    return (
                        <PgTextField
                            modelValue={stored ? "" : typeof value === "string" ? value : ""}
                            onUpdate:modelValue={(next: string) => setValue(field.key, next)}
                            type="password"
                            autocomplete="new-password"
                            placeholder={stored ? t("Stored — leave blank to keep") : ""}
                            density="compact"
                            hideDetails
                            readonly={props.readOnly}
                            error={Boolean(errorText)}
                        />
                    );
                }
                default:
                    return (
                        <PgTextField
                            modelValue={typeof value === "string" ? value : ""}
                            onUpdate:modelValue={(next: string) => setValue(field.key, next)}
                            density="compact"
                            hideDetails
                            error={Boolean(errorText)}
                            readonly={props.readOnly}
                            suffix={field.unit ? ` ${field.unit}` : undefined}
                        />
                    );
            }
        };

        return (): VNodeChild => {
            // Structural controls re-render through this ref; text fields never bump it.
            void renderVersion.value;
            const def = props.def;
            const errors = validateSettingForm(def, draft);
            const extrasCount = Object.keys(draft.extras).length;
            const query = props.query.trim().toLowerCase();
            const visibleFields = (def?.fields ?? []).filter((field) => {
                if (!query) return true;
                const text = [field.key, field.label, field.hint, field.description ?? "", field.unit ?? "", ...(field.options ?? [])].join(" ").toLowerCase();
                return text.includes(query);
            });
            const grouped = new Map<string, SettingFieldDef[]>();
            for (const field of visibleFields) {
                const group = field.group ?? "General";
                const list = grouped.get(group) ?? [];
                list.push(field);
                grouped.set(group, list);
            }
            const groupEntries = [...grouped.entries()].sort((left, right) => {
                const leftIndex = GROUP_ORDER.indexOf(left[0] as SettingFieldGroup);
                const rightIndex = GROUP_ORDER.indexOf(right[0] as SettingFieldGroup);
                return (leftIndex === -1 ? 99 : leftIndex) - (rightIndex === -1 ? 99 : rightIndex);
            });
            return (
                <div style={{ display: "flex", flexDirection: "column", gap: "14px", minInlineSize: 0 }}>
                    {def && def.description && <span style={{ fontSize: "12.5px", color: "var(--pg-ink-muted)", lineHeight: 1.5 }}>{t(def.description)}</span>}
                    {groupEntries.map(([group, fields]) => (
                        <div key={group} style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
                            {groupEntries.length > 1 && (
                                <div style={{ fontSize: "11px", fontWeight: 700, letterSpacing: "0.06em", textTransform: "uppercase", color: "var(--pg-ink-faint)", paddingBottom: "2px", borderBottom: "1px solid var(--pg-border-subtle)" }}>
                                    {t(group)}
                                </div>
                            )}
                            {renderVersion.value >= 0 ? fields.map((field) => {
                                const found = errors.find((entry) => entry.field === field.key);
                                const errorText = found ? t(SETTING_ERROR_MESSAGES[found.code]) : "";
                                // Build the control once, outside the FormField slot. A slot body that
                                // reads the reactive model is re-evaluated on every keystroke, which
                                // recreates the input and drops focus after the first character.
                                const content = control(field, errorText);
                                return (
                                    <FormField key={field.key} label={t(field.label)} hint={t(field.hint)} error={errorText} required={field.required === true && !props.readOnly}>
                                        <div>{content}</div>
                                    </FormField>
                                );
                            }) : null}
                        </div>
                    ))}
                    {visibleFields.length === 0 && query && (
                        <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{t("No fields match this filter.")}</span>
                    )}
                    {(!def || def.fields.length === 0 || extrasCount > 0) && (
                        <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                            {def && def.fields.length > 0 && <span style={{ fontSize: "13px", fontWeight: 500 }}>{t("Other fields")}</span>}
                            <StructuredValueEditor modelValue={draft.extras} onUpdate:modelValue={setExtras} ariaLabel={t("Setting value")} lockStructure={props.readOnly} />
                        </div>
                    )}
                </div>
            );
        };
    },
});
