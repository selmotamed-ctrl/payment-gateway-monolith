<script setup lang="ts">
import { ref } from "vue";
import {
    applyTransforms,
    TRANSFORM_ARG_HINTS,
    TRANSFORM_LIBRARY,
    type TransformName,
    type TransformOperation,
    type TransformResult,
} from "./engine/transforms";
import { useI18n } from "@/lib/i18n";

const { L } = useI18n();

interface StepDraft {
    op: TransformName;
    argsText: string;
}

const input = ref("100.000");
const steps = ref<StepDraft[]>([{ op: "scale", argsText: "[\"1000\"]" }]);
const result = ref<TransformResult | null>(null);
const running = ref(false);
const parseError = ref("");

const operations = [...TRANSFORM_LIBRARY];

const addStep = (): void => {
    steps.value = [...steps.value, { op: "format_decimal", argsText: "[2]" }];
};

const removeStep = (index: number): void => {
    steps.value = steps.value.filter((_entry, position) => position !== index);
};

const onOperationChange = (index: number): void => {
    const step = steps.value[index];
    if (step) step.argsText = TRANSFORM_ARG_HINTS[step.op];
};

const parseArgs = (text: string): (string | number)[] => {
    const trimmed = text.trim();
    if (!trimmed) return [];
    try {
        const parsed = JSON.parse(trimmed) as unknown;
        if (!Array.isArray(parsed)) throw new Error("Arguments must be a JSON array.");
        return parsed.map((entry) => {
            if (typeof entry === "string" || typeof entry === "number") return entry;
            if (typeof entry === "boolean") return String(entry);
            return JSON.stringify(entry);
        });
    } catch (error) {
        throw new Error(`Arguments: ${(error as Error).message}`);
    }
};

const run = async (): Promise<void> => {
    running.value = true;
    parseError.value = "";
    try {
        const operationsToRun: TransformOperation[] = steps.value.map((step) => ({
            op: step.op,
            args: parseArgs(step.argsText),
        }));
        result.value = await applyTransforms(input.value, operationsToRun);
    } catch (error) {
        parseError.value = (error as Error).message;
        result.value = null;
    } finally {
        running.value = false;
    }
};

const reset = (): void => {
    input.value = "100.000";
    steps.value = [{ op: "scale", argsText: "[\"1000\"]" }];
    result.value = null;
    parseError.value = "";
};
</script>

<template>
    <section class="tool-card">
        <header class="tool-card__head">
            <div>
                <p class="eyebrow">{{ L("tool.title") }}</p>
                <h3>{{ L("tool.transform") }}</h3>
            </div>
            <button type="button" class="btn btn--small btn--ghost" @click="reset">{{ L("tool.reset") }}</button>
        </header>
        <p class="tool-note">
            The full 39-operation library of the Rust flow engine, run as a pipeline. Each step receives the previous
            step's value. Arguments are a JSON array, in the same order as the core pipe. `prepend`, `hmac_*` and
            `rsa_sha256_sign` use a literal secret here because the sandbox has no secret resolver; the `template` step
            reads `{value}` plus any `name=value` arguments after the pattern.
        </p>
        <label class="field"><span>Input</span><input v-model="input" class="input" dir="ltr" /></label>
        <div class="field-row field-row--end">
            <p class="eyebrow">Pipeline steps</p>
            <button type="button" class="btn btn--small btn--ghost" @click="addStep">Add step</button>
        </div>
        <ol class="tool-steps">
            <li v-for="(step, index) in steps" :key="index">
                <select v-model="step.op" class="select" @change="onOperationChange(index)">
                    <option v-for="entry in operations" :key="entry" :value="entry">{{ entry }}</option>
                </select>
                <input v-model="step.argsText" class="input" dir="ltr" aria-label="Arguments JSON array" />
                <button type="button" class="btn btn--small btn--ghost" @click="removeStep(index)">Remove</button>
            </li>
        </ol>
        <p v-if="parseError" class="error-text">{{ parseError }}</p>
        <button type="button" class="btn btn--primary" :disabled="running || steps.length === 0" @click="run">
            {{ running ? L("common.loading") : "Run pipeline" }}
        </button>
        <div v-if="result" class="tool-output" aria-live="polite">
            <p class="eyebrow">Result</p>
            <p class="mono break" dir="ltr">{{ result.value }}</p>
            <p v-if="result.error" class="error-text">{{ result.error }}</p>
            <ol v-if="result.steps.length" class="tool-steps">
                <li v-for="(step, index) in result.steps" :key="index">
                    <code>{{ step.operation }}</code>
                    <span class="mono" dir="ltr">{{ step.value }}</span>
                </li>
            </ol>
        </div>
    </section>
</template>
