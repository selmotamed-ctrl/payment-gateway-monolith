<script setup lang="ts">
import { computed, ref } from "vue";
import {
    addSlaHours,
    businessHoursBetween,
    evaluateFlag,
    isLibyaBusinessDay,
    parseCsv,
    parseNumberCsv,
    previewRetryPolicy,
    SLA_PRESETS,
} from "./engine/evolution";
import { useI18n } from "@/lib/i18n";

const { L } = useI18n();

const planes = ["LIVE", "SANDBOX"];

const flagEnabled = ref(true);
const flagPlane = ref("LIVE");
const flagAllowedPlanes = ref("LIVE");
const merchantId = ref("M-100");
const allowMerchants = ref("M-100");
const denyMerchants = ref("M-200");
const rolloutPercent = ref("25");
const startsAt = ref("");
const endsAt = ref("");

const flagResult = computed<{ evaluation: ReturnType<typeof evaluateFlag> | null; error: string }>(() => {
    try {
        const rollout = rolloutPercent.value.trim() === "" ? null : Number(rolloutPercent.value);
        if (rollout !== null && (!Number.isFinite(rollout) || rollout < 0 || rollout > 100)) {
            return { evaluation: null, error: "Rollout must be between 0 and 100." };
        }
        const evaluation = evaluateFlag(
            flagEnabled.value,
            {
                planes: parseCsv(flagAllowedPlanes.value),
                allowMerchants: parseCsv(allowMerchants.value),
                denyMerchants: parseCsv(denyMerchants.value),
                rolloutPercent: rollout,
                startsAt: startsAt.value ? `${startsAt.value}:00Z` : null,
                endsAt: endsAt.value ? `${endsAt.value}:00Z` : null,
            },
            flagPlane.value,
            merchantId.value.trim() || undefined,
        );
        return { evaluation, error: "" };
    } catch (error) {
        return { evaluation: null, error: (error as Error).message };
    }
});

const retryDelays = ref("5000, 30000, 120000, 600000, 3600000");
const retryJitter = ref("10");
const retryAttempts = ref("5");

const retryPreview = computed<{ preview: ReturnType<typeof previewRetryPolicy> | null; error: string }>(() => {
    try {
        return {
            preview: previewRetryPolicy(parseNumberCsv(retryDelays.value), Number(retryJitter.value), Number(retryAttempts.value)),
            error: "",
        };
    } catch (error) {
        return { preview: null, error: (error as Error).message };
    }
});

const presetKey = ref("OPERATOR_CASE|HIGH");
const slaHours = ref("8");
const slaBusinessHours = ref(true);
const slaStart = ref(defaultStart());
const holidayDates = ref("");

const slaPreset = computed(() => SLA_PRESETS.find((preset) => `${preset.domain}|${preset.severity}` === presetKey.value));

const applyPreset = (): void => {
    const preset = slaPreset.value;
    if (!preset) return;
    slaHours.value = String(preset.hours);
    slaBusinessHours.value = preset.businessHours;
};

const slaPreview = computed<{ deadline: string; skipped: string[]; elapsed: number; startLocal: string; error: string }>(() => {
    try {
        const start = parseLibyaWallClock(slaStart.value);
        if (!start) return { deadline: "", skipped: [], elapsed: 0, startLocal: "", error: "Enter a start date and time." };
        const hours = Number(slaHours.value);
        if (!Number.isFinite(hours) || hours < 0) {
            return { deadline: "", skipped: [], elapsed: 0, startLocal: "", error: "SLA hours must be a non-negative number." };
        }
        const holidays = parseCsv(holidayDates.value);
        const result = addSlaHours(start, hours, slaBusinessHours.value, holidays);
        return {
            deadline: formatLibyaWallClock(result.deadline),
            skipped: result.skippedDays,
            elapsed: businessHoursBetween(start, result.deadline, holidays),
            startLocal: formatLibyaWallClock(start),
            error: "",
        };
    } catch (error) {
        return { deadline: "", skipped: [], elapsed: 0, startLocal: "", error: (error as Error).message };
    }
});

function defaultStart(): string {
    const now = new Date();
    const libya = new Date(now.getTime() + 2 * 60 * 60 * 1000);
    return libya.toISOString().slice(0, 16);
}

function parseLibyaWallClock(value: string): Date | null {
    if (!value) return null;
    const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(value);
    if (!match) return null;
    const [, year, month, day, hour, minute] = match;
    return new Date(Date.UTC(Number(year), Number(month) - 1, Number(day), Number(hour), Number(minute)) - 2 * 60 * 60 * 1000);
}

function formatLibyaWallClock(date: Date): string {
    const libya = new Date(date.getTime() + 2 * 60 * 60 * 1000);
    return `${libya.toISOString().slice(0, 10)} ${libya.toISOString().slice(11, 16)}`;
}

function formatMs(value: number): string {
    if (value < 1000) return `${value} ms`;
    if (value < 60_000) return `${(value / 1000).toFixed(1)} s`;
    if (value < 3_600_000) return `${(value / 60_000).toFixed(1)} min`;
    return `${(value / 3_600_000).toFixed(2)} h`;
}

const weekdayLabel = (date: string): string => {
    try {
        return new Date(`${date}T00:00:00.000Z`).toLocaleDateString("en-GB", { weekday: "long", timeZone: "UTC" });
    } catch {
        return "";
    }
};
</script>

<template>
    <section class="tool-card">
        <header class="tool-card__head">
            <div>
                <p class="eyebrow">{{ L("tool.title") }}</p>
                <h3>Evolution policy and flag simulator</h3>
            </div>
            <button
                type="button"
                class="btn btn--small btn--ghost"
                @click="
                    flagEnabled = true;
                    flagPlane = 'LIVE';
                    flagAllowedPlanes = 'LIVE';
                    merchantId = 'M-100';
                    allowMerchants = 'M-100';
                    denyMerchants = 'M-200';
                    rolloutPercent = '25';
                    startsAt = '';
                    endsAt = '';
                    retryDelays = '5000, 30000, 120000, 600000, 3600000';
                    retryJitter = '10';
                    retryAttempts = '5';
                    presetKey = 'OPERATOR_CASE|HIGH';
                    applyPreset();
                    slaStart = defaultStart();
                    holidayDates = '';
                "
            >
                {{ L("tool.reset") }}
            </button>
        </header>
        <p class="tool-note">
            Preview the runtime rules from `pg-config` and `pg-workers`: deterministic flag evaluation, retry backoff
            and the Libya business calendar. Nothing is saved.
        </p>

        <h4>Feature flag evaluation</h4>
        <div class="field-row">
            <label class="field">
                <input v-model="flagEnabled" type="checkbox" />
                <span>Enabled</span>
            </label>
            <label class="field">
                <span>Evaluate on plane</span>
                <select v-model="flagPlane" class="select">
                    <option v-for="plane in planes" :key="plane" :value="plane">{{ plane }}</option>
                </select>
            </label>
            <label class="field"><span>Allowed planes (comma separated, empty = all)</span><input v-model="flagAllowedPlanes" class="input" dir="ltr" /></label>
            <label class="field"><span>Merchant id (optional)</span><input v-model="merchantId" class="input" dir="ltr" /></label>
        </div>
        <div class="field-row">
            <label class="field"><span>Allow merchants (comma separated)</span><input v-model="allowMerchants" class="input" dir="ltr" /></label>
            <label class="field"><span>Deny merchants (comma separated)</span><input v-model="denyMerchants" class="input" dir="ltr" /></label>
            <label class="field"><span>Rollout % (empty = none)</span><input v-model="rolloutPercent" class="input" dir="ltr" /></label>
        </div>
        <div class="field-row">
            <label class="field"><span>Starts at (UTC, optional)</span><input v-model="startsAt" type="datetime-local" class="input" dir="ltr" /></label>
            <label class="field"><span>Ends at (UTC, optional)</span><input v-model="endsAt" type="datetime-local" class="input" dir="ltr" /></label>
        </div>
        <div v-if="flagResult.error" class="error-text">{{ flagResult.error }}</div>
        <div v-else-if="flagResult.evaluation" class="tool-output">
            <p class="eyebrow">Result</p>
            <p class="chip" :class="flagResult.evaluation?.enabled ? 'chip--success' : 'chip--danger'">
                {{ flagResult.evaluation?.enabled ? "ON" : "OFF" }} · {{ flagResult.evaluation?.reason }}
            </p>
            <p v-if="flagResult.evaluation?.bucket !== undefined" class="mono">
                bucket {{ flagResult.evaluation.bucket }} / 100 for {{ merchantId }}
            </p>
            <p class="tool-note">
                The bucket is FNV-1a 32 over the merchant id UTF-16 code units modulo 100. Deny is checked before allow,
                and allow before the percentage.
            </p>
        </div>

        <h4>Retry policy preview</h4>
        <div class="field-row">
            <label class="field"><span>Delays in ms (comma separated)</span><input v-model="retryDelays" class="input" dir="ltr" /></label>
            <label class="field"><span>Jitter %</span><input v-model="retryJitter" class="input" dir="ltr" /></label>
            <label class="field"><span>Max attempts</span><input v-model="retryAttempts" class="input" dir="ltr" /></label>
        </div>
        <div v-if="retryPreview.error" class="error-text">{{ retryPreview.error }}</div>
        <div v-else-if="retryPreview.preview" class="tool-output">
            <div class="table-wrap">
            <table class="data-table">
                <thead>
                    <tr><th>Attempt</th><th>Base</th><th>Range</th><th>Cumulative</th></tr>
                </thead>
                <tbody>
                    <tr v-for="row in retryPreview.preview?.attempts" :key="row.attempt">
                        <td>{{ row.attempt }}</td>
                        <td>{{ formatMs(row.baseMs) }}</td>
                        <td>{{ formatMs(row.minMs) }} – {{ formatMs(row.maxMs) }}</td>
                        <td>{{ formatMs(row.cumulativeMinMs) }} – {{ formatMs(row.cumulativeMaxMs) }}</td>
                    </tr>
                </tbody>
            </table>
            </div>
            <p class="tool-note">
                Total base budget {{ formatMs(retryPreview.preview?.totalMinMs ?? 0) }} to
                {{ formatMs(retryPreview.preview?.totalMaxMs ?? 0) }} with jitter. The last delay repeats after the array ends.
            </p>
        </div>

        <h4>SLA and regional calendar preview</h4>
        <div class="field-row">
            <label class="field">
                <span>Policy</span>
                <select v-model="presetKey" class="select" @change="applyPreset">
                    <option v-for="preset in SLA_PRESETS" :key="`${preset.domain}|${preset.severity}`" :value="`${preset.domain}|${preset.severity}`">
                        {{ preset.domain }} · {{ preset.severity }} · {{ preset.hours }}h
                    </option>
                </select>
            </label>
            <label class="field"><span>Hours</span><input v-model="slaHours" class="input" dir="ltr" /></label>
            <label class="field">
                <input v-model="slaBusinessHours" type="checkbox" />
                <span>Business hours</span>
            </label>
        </div>
        <div class="field-row">
            <label class="field"><span>Start (Libya wall clock)</span><input v-model="slaStart" type="datetime-local" class="input" dir="ltr" /></label>
            <label class="field"><span>Holiday overrides (YYYY-MM-DD, comma separated)</span><input v-model="holidayDates" class="input" dir="ltr" /></label>
        </div>
        <div v-if="slaPreview.error" class="error-text">{{ slaPreview.error }}</div>
        <div v-else-if="slaPreview.deadline" class="tool-output">
            <p class="eyebrow">Deadline (Africa/Tripoli)</p>
            <p class="mono">{{ slaPreview.deadline }}</p>
            <p class="tool-note">
                Start {{ slaPreview.startLocal }} · {{ slaPreview.elapsed?.toFixed(2) }} hours counted ·
                {{ slaBusinessHours ? "Sunday–Thursday business days" : "clock hours, including nights and weekends" }}
            </p>
            <p v-if="slaPreview.skipped && slaPreview.skipped.length" class="tool-note">
                Skipped:
                <span v-for="date in slaPreview.skipped" :key="date">{{ date }} ({{ weekdayLabel(date) }}), </span>
            </p>
            <p class="tool-note">
                A business day contributes 24 business hours; Friday, Saturday and any holiday override contribute none.
                A known day can be checked at
                <span class="mono">isLibyaBusinessDay("{{ slaStart.slice(0, 10) }}")</span>.
            </p>
        </div>
    </section>
</template>
