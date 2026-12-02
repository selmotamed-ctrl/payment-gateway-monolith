<script setup lang="ts">
import { computed, ref } from "vue";
import {
    COMMON_SIGNATURE_FAILURES,
    computeSignature,
    CRYPTO_ALGORITHM_LABELS,
    CRYPTO_ALGORITHMS,
    CRYPTO_MODE_LABELS,
    CRYPTO_MODES,
    type CryptoAlgorithm,
    type CryptoInput,
    type CryptoMode,
    type CryptoResult,
    type JsonValue,
    type KeyEncoding,
    type OutputEncoding,
} from "./engine/crypto";
import { useI18n } from "@/lib/i18n";

const { L } = useI18n();
const mode = ref<CryptoMode>("SORTED_KEY_VALUE_AMP");
const algorithm = ref<CryptoAlgorithm>("HMAC_SHA256");
const key = ref("local-demo-key");
const keyEncoding = ref<KeyEncoding>("UTF8");
const outputEncoding = ref<OutputEncoding>("HEX_LOWER");
const timestamp = ref("1700000000");
const body = ref('{"amount":"100.000","currency":"LYD"}');
const fieldsText = ref('{\n  "amount": "100.000",\n  "currency": "LYD",\n  "reference": "PL-48213"\n}');
const included = ref("");
const excluded = ref("");
const template = ref("{reference}|{amount}|{currency}");
const separator = ref("");
const privateKeyPem = ref("");
const output = ref<CryptoResult | null>(null);
const parseError = ref("");
const expected = ref("");
const match = ref<boolean | null>(null);

const modes = computed(() => CRYPTO_MODES.map((value) => ({ value, label: CRYPTO_MODE_LABELS[value] })));
const algorithms = computed(() => CRYPTO_ALGORITHMS.map((value) => ({ value, label: CRYPTO_ALGORITHM_LABELS[value] })));
const needsTemplate = computed(() => mode.value === "TEMPLATE_STRING");
const needsBody = computed(
    () =>
        mode.value === "RAW_BODY" ||
        mode.value === "MYPAY_RAW_BODY" ||
        mode.value === "TIMESTAMP_DOT_RAW_BODY" ||
        mode.value === "DPAY_WEBHOOK_VERIFY",
);
const needsTimestamp = computed(() => mode.value === "TIMESTAMP_DOT_RAW_BODY" || mode.value === "DPAY_WEBHOOK_VERIFY");
const needsFields = computed(
    () =>
        mode.value === "MOAMALAT_SECURE_HASH" ||
        mode.value === "SORTED_KEY_VALUE_AMP" ||
        mode.value === "PLUTU_CALLBACK_HASH" ||
        mode.value === "SORTED_VALUES_HASH" ||
        mode.value === "TEMPLATE_STRING" ||
        mode.value === "JSON_CANONICAL",
);
const usesSeparator = computed(() => mode.value === "PLUTU_CALLBACK_HASH" || mode.value === "SORTED_VALUES_HASH");
const isRsa = computed(() => algorithm.value === "RSA_SHA256");

const splitList = (value: string): string[] =>
    value
        .split(",")
        .map((entry) => entry.trim())
        .filter(Boolean);

const parseFields = (): Record<string, JsonValue> | null => {
    try {
        const parsed = JSON.parse(fieldsText.value || "{}") as unknown;
        if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
            parseError.value = "Fields must be a JSON object, for example {\"amount\": \"100.000\"}.";
            return null;
        }
        parseError.value = "";
        return parsed as Record<string, JsonValue>;
    } catch (error) {
        parseError.value = `Fields JSON: ${(error as Error).message}`;
        return null;
    }
};

const run = async (): Promise<void> => {
    const fields = parseFields();
    if (needsFields.value && fields === null) {
        output.value = null;
        return;
    }
    const input: CryptoInput = {
        mode: mode.value,
        algorithm: algorithm.value,
        key: key.value,
        keyEncoding: keyEncoding.value,
        outputEncoding: outputEncoding.value,
        fields: fields ?? {},
        timestamp: timestamp.value,
        rawBody: body.value,
        includedFields: splitList(included.value),
        excludedFields: splitList(excluded.value),
        templateString: template.value,
        valueSeparator: separator.value,
        privateKeyPem: privateKeyPem.value,
    };
    output.value = await computeSignature(input);
    match.value = expected.value.trim()
        ? output.value.output.toLowerCase() === expected.value.trim().toLowerCase()
        : null;
};

const reset = (): void => {
    mode.value = "SORTED_KEY_VALUE_AMP";
    algorithm.value = "HMAC_SHA256";
    key.value = "local-demo-key";
    keyEncoding.value = "UTF8";
    outputEncoding.value = "HEX_LOWER";
    timestamp.value = "1700000000";
    body.value = '{"amount":"100.000","currency":"LYD"}';
    fieldsText.value = '{\n  "amount": "100.000",\n  "currency": "LYD",\n  "reference": "PL-48213"\n}';
    included.value = "";
    excluded.value = "";
    template.value = "{reference}|{amount}|{currency}";
    separator.value = "";
    privateKeyPem.value = "";
    output.value = null;
    parseError.value = "";
    expected.value = "";
    match.value = null;
};
</script>

<template>
    <section class="tool-card">
        <header class="tool-card__head">
            <div>
                <p class="eyebrow">{{ L("tool.title") }}</p>
                <h3>{{ L("tool.crypto") }}</h3>
            </div>
            <button type="button" class="btn btn--small btn--ghost" @click="reset">{{ L("tool.reset") }}</button>
        </header>
        <p class="tool-note">
            All ten canonicalisation modes and all four algorithms of the core signing engine. Fields are typed JSON,
            keys sort by UTF-16 code units exactly like JavaScript, and a number renders as `String(number)`.
        </p>
        <div class="field-row">
            <label class="field">
                <span>Canonical mode</span>
                <select v-model="mode" class="select">
                    <option v-for="entry in modes" :key="entry.value" :value="entry.value">{{ entry.label }}</option>
                </select>
            </label>
            <label class="field">
                <span>Algorithm</span>
                <select v-model="algorithm" class="select">
                    <option v-for="entry in algorithms" :key="entry.value" :value="entry.value">{{ entry.label }}</option>
                </select>
            </label>
        </div>
        <div class="field-row">
            <label class="field">
                <span>Key encoding</span>
                <select v-model="keyEncoding" class="select">
                    <option value="UTF8">UTF-8</option>
                    <option value="HEX">HEX</option>
                    <option value="BASE64">BASE64</option>
                </select>
            </label>
            <label class="field">
                <span>Output</span>
                <select v-model="outputEncoding" class="select">
                    <option value="HEX_LOWER">hex lower</option>
                    <option value="HEX_UPPER">hex upper</option>
                    <option value="BASE64">base64</option>
                </select>
            </label>
        </div>
        <label class="field"><span>Key</span><input v-model="key" class="input" dir="ltr" /></label>
        <template v-if="needsFields">
            <label class="field">
                <span>Fields (JSON object; strings, numbers, booleans, null, arrays and nested objects)</span>
                <textarea v-model="fieldsText" class="input textarea" rows="6" dir="ltr" />
            </label>
            <p v-if="parseError" class="error-text">{{ parseError }}</p>
            <div class="field-row">
                <label class="field"><span>Include fields (comma separated, optional)</span><input v-model="included" class="input" dir="ltr" /></label>
                <label class="field"><span>Exclude fields (comma separated; exclusion wins)</span><input v-model="excluded" class="input" dir="ltr" /></label>
            </div>
        </template>
        <label v-if="needsTemplate" class="field">
            <span>Template string (`{key}` or `{{key}}`, dotted paths allowed)</span>
            <input v-model="template" class="input" dir="ltr" />
        </label>
        <label v-if="usesSeparator" class="field">
            <span>Value separator (empty means no separator)</span>
            <input v-model="separator" class="input" dir="ltr" />
        </label>
        <div class="field-row">
            <label v-if="needsTimestamp" class="field"><span>Timestamp</span><input v-model="timestamp" class="input" dir="ltr" /></label>
            <label v-if="needsBody" class="field"><span>Raw body</span><input v-model="body" class="input" dir="ltr" /></label>
        </div>
        <label v-if="isRsa" class="field">
            <span>RSA private key (PKCS#8 PEM; stays in this browser)</span>
            <textarea v-model="privateKeyPem" class="input textarea" rows="4" dir="ltr" placeholder="-----BEGIN PRIVATE KEY-----" />
        </label>
        <div class="field-row field-row--end">
            <label class="field"><span>Expected signature (optional)</span><input v-model="expected" class="input" dir="ltr" /></label>
            <button type="button" class="btn btn--primary" @click="run">Sign</button>
        </div>
        <div v-if="output" class="tool-output" aria-live="polite">
            <p class="eyebrow">Canonical string</p>
            <pre class="mono break" dir="ltr">{{ output.canonicalVisible || "—" }}</pre>
            <p class="eyebrow">{{ algorithm }} · {{ output.keyBytes }} key bytes · {{ output.canonicalBytes }} canonical bytes</p>
            <pre class="mono break" dir="ltr">{{ output.output || "—" }}</pre>
            <p v-if="output.error" class="error-text">{{ output.error }}</p>
            <p v-if="match !== null" class="chip" :class="match ? 'chip--success' : 'chip--danger'">
                {{ match ? "Signatures match" : "Signatures differ" }}
            </p>
            <details v-if="!match" class="helper-details">
                <summary>Common reasons a signature fails</summary>
                <ul>
                    <li v-for="entry in COMMON_SIGNATURE_FAILURES" :key="entry">{{ entry }}</li>
                </ul>
            </details>
        </div>
    </section>
</template>
