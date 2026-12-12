import { ref, shallowRef, toRaw, watch, type PropType, type VNodeChild } from "vue";
import { dc, defineComponent } from "@/utils/dc";
import {PgButton, PgAutocomplete, PgSwitch, PgTextField} from "@pg/ui";
import { useLocale } from "@/utils/vael-compat";
import { ChipListInput } from "./ChipListInput";
import { RepeatableRows } from "./RepeatableRows";
import {
    blankLike,
    defaultForTreeKind,
    humanizeKey,
    isPlainObject,
    treeKindOf,
    validateNewKey,
    withKey,
    withoutKey,
    type JsonObject,
    type TreeKind,
} from "./model/jsonTree";

const MAX_DEPTH = 6;

const TREE_KIND_LABELS: { value: TreeKind; label: string }[] = [
    { value: "text", label: "Text" },
    { value: "number", label: "Number" },
    { value: "boolean", label: "Yes / No" },
    { value: "list", label: "List" },
    { value: "group", label: "Group" },
];

/**
 * Generic, lossless editor for any JSON value. Objects become labelled field rows
 * (add / remove a field), lists of scalars become chips, lists of objects become
 * repeatable rows, booleans switches and numbers numeric inputs. Nothing is ever
 * rendered as raw JSON, and every key of the input is shown, so nothing is lost.
 */
/**
 * Isolated add-field row. Its local state must not be part of the tree render, or typing a new
 * field name would re-render (and unmount) the row after the first character.
 */
const AddFieldRow = dc(
    (
        props: { onSubmit: (key: string, kind: TreeKind) => string | null },
        _expose,
        _ctx,
    ) => {
        const { t } = useLocale();
        const key = ref("");
        const kind = ref<TreeKind>("text");
        const error = ref("");
        const submitWithKind = () => {
            const message = props.onSubmit(key.value, kind.value);
            if (message) {
                error.value = message;
                return;
            }
            key.value = "";
            kind.value = "text";
            error.value = "";
        };
        return () => (
            <div style={{ display: "flex", flexWrap: "wrap", gap: "8px", alignItems: "flex-start" }}>
                <PgTextField
                    modelValue={key.value}
                    onUpdate:modelValue={(value: string) => {
                        key.value = value;
                        error.value = "";
                    }}
                    placeholder={t("New field name")}
                    aria-label={t("New field name")}
                    density="compact"
                    hideDetails={!error.value}
                    errorMessages={error.value ? [error.value] : []}
                    style={{ flex: "1 1 160px", minInlineSize: 0 }}
                    onKeydown={(event: KeyboardEvent) => {
                        if (event.key === "Enter") {
                            event.preventDefault();
                            submitWithKind();
                        }
                    }}
                />
                <PgAutocomplete
                    modelValue={kind.value}
                    onUpdate:modelValue={(value: TreeKind) => (kind.value = value)}
                    items={TREE_KIND_LABELS.map((entry) => ({ title: t(entry.label), value: entry.value }))}
                    aria-label={t("Field type")}
                    density="compact"
                    hideDetails
                    style={{ flex: "0 0 130px" }}
                />
                <PgButton variant="tonal" size="small" prependIcon="mdi-plus" onClick={submitWithKind}>{t("Add field")}</PgButton>
            </div>
        );
    },
    { props: { onSubmit: { type: Function, required: true } } },
);

export const StructuredValueEditor = defineComponent({
    name: "StructuredValueEditor",
    // Structural changes (add/remove) re-render this editor; leaf typing never bumps `revision`.
    rerender: true,
    props: {
        modelValue: { type: null as unknown as PropType<unknown> },
        /** Hide the "add field" row (read-mostly objects). */
        lockStructure: { type: Boolean, default: false },
        depth: { type: Number, default: 0 },
        ariaLabel: { type: String, default: "" },
    },
    emits: ["update:modelValue"],
    setup(props, { emit }) {
        const { t } = useLocale();
        // The editor owns a plain (non-reactive) clone of the model. With `rerender: true`,
        // reading a reactive parent object would track every key and re-render on each keystroke.
        // Leaf typing mutates this clone in place and emits it; structural changes bump `revision`.
        const cloneJson = (value: unknown): unknown =>
            value === undefined ? undefined : (JSON.parse(JSON.stringify(value)) as unknown);
        const model = shallowRef<unknown>(cloneJson(props.modelValue));
        const revision = ref(0);
        watch(
            () => props.modelValue,
            (next) => {
                // Our own emits carry the object already stored in `model`; an external reset or a
                // newly opened record has a different identity and must replace the draft.
                if (toRaw(next) === model.value) return;
                model.value = cloneJson(next);
                revision.value += 1;
            },
        );
        const emitModel = (next: unknown) => emit("update:modelValue", next);
        const bump = () => {
            revision.value += 1;
        };
        const updateField = (target: JsonObject, key: string, next: unknown) => {
            target[key] = next;
            emitModel(target);
        };

        const scalarEditor = (value: unknown, onChange: (next: unknown) => void, label: string): VNodeChild => {
            const kind = treeKindOf(value);
            if (kind === "boolean") {
                return (
                    <PgSwitch
                        modelValue={value === true}
                        onUpdate:modelValue={(next: boolean | null) => {
                            onChange(next === true);
                            bump();
                        }}
                        color="primary"
                        density="compact"
                        hideDetails
                        aria-label={label}
                    />
                );
            }
            if (kind === "number") {
                return (
                    <PgTextField
                        type="number"
                        modelValue={String(value)}
                        onUpdate:modelValue={(next: string) => {
                            const parsed = Number(next);
                            if (next.trim() !== "" && Number.isFinite(parsed)) onChange(parsed);
                        }}
                        density="compact"
                        hideDetails
                        aria-label={label}
                    />
                );
            }
            return (
                <PgTextField
                    modelValue={typeof value === "string" ? value : ""}
                    onUpdate:modelValue={(next: string) => onChange(next)}
                    density="compact"
                    hideDetails
                    aria-label={label}
                />
            );
        };

        const valueEditor = (value: unknown, onChange: (next: unknown) => void, label: string, depth: number): VNodeChild => {
            const kind = treeKindOf(value);
            if (kind === "group") {
                if (depth >= MAX_DEPTH) return <span style={{ color: "var(--pg-ink-muted)", fontSize: "12px" }}>{t("Too deeply nested to edit here")}</span>;
                return <StructuredValueEditor modelValue={value} depth={depth + 1} lockStructure={props.lockStructure} onUpdate:modelValue={onChange} ariaLabel={label} />;
            }
            if (kind === "list") {
                const list = value as unknown[];
                if (list.every((entry) => entry === null || typeof entry !== "object")) {
                    return (
                        <ChipListInput
                            modelValue={list as (string | number)[]}
                            onUpdate:modelValue={(next) => {
                                onChange(next);
                                bump();
                            }}
                            ariaLabel={label}
                        />
                    );
                }
                return (
                    <RepeatableRows
                        count={list.length}
                        addLabel={t("Add item")}
                        rowLabel={(index: number) => `${label} ${index + 1}`}
                        onAdd={() => {
                            onChange([...list, blankLike(list[list.length - 1])]);
                            bump();
                        }}
                        onRemove={(index: number) => {
                            onChange(list.filter((_, position) => position !== index));
                            bump();
                        }}
                        v-slots={{
                            default: ({ index }: { index: number }) =>
                                valueEditor(list[index], (next) => onChange(list.map((entry, position) => (position === index ? next : entry))), `${label} ${index + 1}`, depth + 1),
                        }}
                    />
                );
            }
            return scalarEditor(value, onChange, label);
        };

        const addField = (rawKey: string, kind: TreeKind): string | null => {
            const target = isPlainObject(model.value) ? model.value : {};
            const code = validateNewKey(target, rawKey);
            if (code) {
                return code === "EMPTY" ? t("Enter a field name") : code === "DUPLICATE" ? t("This field already exists") : t("Use letters, digits, dots, colons, underscores or hyphens.");
            }
            const next = withKey(target, rawKey.trim(), defaultForTreeKind(kind));
            model.value = next;
            emitModel(next);
            bump();
            return null;
        };

        return (): VNodeChild => {
            void revision.value;
            const root = model.value;
            if (!isPlainObject(root)) {
                return valueEditor(
                    root,
                    (next) => {
                        model.value = next;
                        emitModel(next);
                    },
                    props.ariaLabel || t("Value"),
                    props.depth,
                );
            }
            const entries = Object.entries(root);
            return (
                <div style={{ display: "flex", flexDirection: "column", gap: "10px", minInlineSize: 0 }}>
                    {entries.length === 0 && <span style={{ fontSize: "12.5px", color: "var(--pg-ink-muted)" }}>{t("No fields yet")}</span>}
                    {revision.value >= 0 ? entries.map(([key, value]) => {
                        const nested = treeKindOf(value) === "group" || (treeKindOf(value) === "list" && (value as unknown[]).some((entry) => entry !== null && typeof entry === "object"));
                        return (
                            <div
                                key={key}
                                style={{
                                    display: "grid",
                                    gridTemplateColumns: nested ? "1fr" : "minmax(110px, 190px) 1fr auto",
                                    gap: "6px 10px",
                                    alignItems: "start",
                                    paddingInlineStart: props.depth > 0 ? "10px" : 0,
                                    borderInlineStart: props.depth > 0 ? "2px solid var(--pg-border-subtle)" : "none",
                                }}
                            >
                                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px", minInlineSize: 0, paddingBlockStart: nested ? 0 : "8px" }}>
                                    <span title={key} style={{ fontSize: "12.5px", fontWeight: 500, color: "var(--pg-ink-primary)", overflowWrap: "anywhere" }}>
                                        {humanizeKey(key)}
                                    </span>
                                    {nested && !props.lockStructure && (
                                        <PgButton
                                            icon="mdi-delete-outline"
                                            variant="text"
                                            size="small"
                                            color="error"
                                            aria-label={`${t("Remove")} ${humanizeKey(key)}`}
                                            onClick={() => {
                                                const next = withoutKey(root, key);
                                                model.value = next;
                                                emitModel(next);
                                                bump();
                                            }}
                                        />
                                    )}
                                </div>
                                <div style={{ minInlineSize: 0 }}>
                                    {valueEditor(value, (next) => updateField(root, key, next), humanizeKey(key), props.depth)}
                                </div>
                                {!nested && !props.lockStructure && (
                                    <PgButton
                                        icon="mdi-delete-outline"
                                        variant="text"
                                        size="small"
                                        color="error"
                                        aria-label={`${t("Remove")} ${humanizeKey(key)}`}
                                        onClick={() => {
                                            const next = withoutKey(root, key);
                                            model.value = next;
                                            emitModel(next);
                                            bump();
                                        }}
                                    />
                                )}
                            </div>
                        );
                    }) : null}
                    {!props.lockStructure && props.depth < MAX_DEPTH && <AddFieldRow onSubmit={addField} />}
                </div>
            );
        };
    },
});
