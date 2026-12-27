import { dc } from "@/utils/dc";
import { computed } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { PgTextField, PgAutocomplete } from "@pg/ui";
import { ThemedView } from "@pg/ui";
import { FormField } from "@pg/ui";
import { normalizeFieldValue } from "@/utils/zReady";
import type { RailFieldDescriptor } from "@/components/renderers/types";

export type RailFieldFormProps = {
    fields: RailFieldDescriptor[];
    values: Record<string, string>;
    errors: Record<string, string>;
    onChange: (key: string, value: string) => void;
};

// Keep the list effect dependent only on descriptors. Value/error reads belong
// inside each field so Vapor never rebuilds the mapped children during editing.
const RailField = dc(
    (props: RailFieldFormProps & { field: RailFieldDescriptor }) => {
        const { t, current } = useLocale();

        const labelFor = (field: RailFieldDescriptor) => {
            const arabic = field.labelAr;
            const english = field.labelEn;
            return current.value === "ar" ? arabic || english : english || arabic;
        };

        const placeholderFor = (field: RailFieldDescriptor) => {
            const arabic = field.placeholderAr;
            const english = field.placeholderEn;
            return current.value === "ar" ? arabic || english : english || arabic;
        };

        return () => {
            const field = props.field;

            if (field.inputType === "select") {
                return (
                    <FormField data-field={field.key} label={labelFor(field)} error={props.errors[field.key]} required={field.required}>
                        <PgAutocomplete
                            items={(field.options ?? []).map((option) => ({ title: option, value: option }))}
                            aria-label={labelFor(field)}
                            placeholder={placeholderFor(field) ?? undefined}
                            modelValue={props.values[field.key] ?? ""}
                            error={!!props.errors[field.key]}
                            required={field.required}
                            onUpdate:modelValue={(raw: string) => props.onChange(field.key, normalizeFieldValue(field, raw))}
                        />
                    </FormField>
                );
            }
            return (
                <FormField data-field={field.key} label={labelFor(field)} error={props.errors[field.key]} required={field.required}>
                    <PgTextField
                        aria-label={labelFor(field)}
                        placeholder={placeholderFor(field) ?? undefined}
                        modelValue={props.values[field.key] ?? ""}
                        error={!!props.errors[field.key]}
                        required={field.required}
                        type={field.sensitivity === "PAN" || field.sensitivity === "SENSITIVE" ? "password" : "text"}
                        inputmode={field.inputType === "phone" ? "tel" : ["numeric", "otp"].includes(field.inputType) ? "numeric" : undefined}
                        dir={field.inputType === "text" ? "auto" : "ltr"}
                        autocomplete={field.inputType === "phone" ? "tel" : "off"}
                        onUpdate:modelValue={(raw: string) => props.onChange(field.key, normalizeFieldValue(field, raw))}
                    />
                </FormField>
            );
        };
    },
    { props: ["field", "values", "errors", "onChange"] },
);

export const RailFieldForm = dc(
    (props: RailFieldFormProps) => {
        const visibleFields = computed(() => props.fields ?? []);

        return () => (
            <ThemedView style={{ gap: "14px", width: "100%" }}>
                {visibleFields.value.map((field) => {
                    return <RailField key={field.key} field={field} values={props.values} errors={props.errors} onChange={props.onChange} />;
                })}
            </ThemedView>
        );
    },
    {
        props: ["fields", "values", "errors", "onChange"],
    },
);

export default RailFieldForm;
