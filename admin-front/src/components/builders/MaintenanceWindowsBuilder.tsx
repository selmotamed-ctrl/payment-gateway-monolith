import { ref, type PropType, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import {PgTextField} from "@pg/ui";
import { useLocale } from "@/utils/vael-compat";
import {FormField} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import { RepeatableRows } from "./RepeatableRows";
import { WINDOW_ERROR_MESSAGES } from "./messages";
import {
    blankMaintenanceWindow,
    maintenanceWindowState,
    validateMaintenanceWindows,
    type MaintenanceWindowRow,
} from "./model/maintenanceWindows";

const STATE_TONE = { ACTIVE: "warning", UPCOMING: "info", PAST: "neutral" } as const;
const STATE_LABEL = { ACTIVE: "In maintenance now", UPCOMING: "Upcoming", PAST: "Finished" } as const;

/**
 * Maintenance windows of a route: `[{ start, end }]`. Times are edited in UTC (`datetime-local`
 * text) so the stored ISO instants do not depend on the operator's time zone. A route is excluded
 * from checkout while `start <= now < end`. `readonly` renders the same rows without editing.
 */
export const MaintenanceWindowsBuilder = defineComponent({
    name: "MaintenanceWindowsBuilder",
    props: {
        modelValue: { type: Array as PropType<MaintenanceWindowRow[]>, required: true },
        readonly: { type: Boolean, default: false },
    },
    emits: ["update:modelValue"],
    rerender: true,
    setup(props, { emit }) {
        const { t } = useLocale();
        const renderVersion = ref(0);
        const draft: MaintenanceWindowRow[] = props.modelValue.map((row) => ({ ...row }));
        const emitDraft = () => emit("update:modelValue", draft.map((row) => ({ ...row })));
        const patchRow = (index: number, change: Partial<Pick<MaintenanceWindowRow, "start" | "end">>) => {
            Object.assign(draft[index]!, change);
            emitDraft();
        };

        return (): VNodeChild => {
            // Top-level dependency for `rerender: true`; never returns in practice.
            if (renderVersion.value < 0) return null;
            const errors = validateMaintenanceWindows(draft);
            const errorFor = (index: number, field: "start" | "end"): string => {
                const found = errors.find((entry) => entry.index === index && entry.field === field);
                return found ? t(WINDOW_ERROR_MESSAGES[found.code]) : "";
            };
            return (
                <div style={{ display: "flex", flexDirection: "column", gap: "8px", minInlineSize: 0 }}>
                    <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{t("All times are UTC.")}</span>
                    <RepeatableRows
                        count={draft.length}
                        disabled={props.readonly}
                        addLabel={t("Add maintenance window")}
                        emptyLabel={t("No maintenance windows.")}
                        removeLabel={t("Remove window")}
                        rowLabel={(index: number) => `${t("Maintenance window")} ${index + 1}`}
                        onAdd={() => { draft.push(blankMaintenanceWindow()); renderVersion.value += 1; emitDraft(); }}
                        onRemove={(index: number) => { draft.splice(index, 1); renderVersion.value += 1; emitDraft(); }}
                        v-slots={{
                            default: ({ index }: { index: number }) => {
                                const row = draft[index]!;
                                const state = maintenanceWindowState(row);
                                return (
                                    <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(190px, 1fr))", gap: "10px 12px", alignItems: "start" }}>
                                        <FormField label={t("Start (UTC)")} error={errorFor(index, "start")}>
                                            <PgTextField type="datetime-local" modelValue={row.start} onUpdate:modelValue={(value: string) => patchRow(index, { start: value })} readonly={props.readonly} density="compact" hideDetails />
                                        </FormField>
                                        <FormField label={t("End (UTC)")} error={errorFor(index, "end")}>
                                            <PgTextField type="datetime-local" modelValue={row.end} onUpdate:modelValue={(value: string) => patchRow(index, { end: value })} readonly={props.readonly} density="compact" hideDetails />
                                        </FormField>
                                        {state && (
                                            <div>
                                                <StatusBadge status={state} label={t(STATE_LABEL[state])} toneOverride={STATE_TONE[state]} />
                                            </div>
                                        )}
                                    </div>
                                );
                            },
                        }}
                    />
                </div>
            );
        };
    },
});
