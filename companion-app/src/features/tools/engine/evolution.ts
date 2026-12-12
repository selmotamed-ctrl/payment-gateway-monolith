/**
 * Feature flag, retry and SLA/calendar preview used by the Evolution Policy Lab.
 *
 * The flag evaluator mirrors `backend-rs/crates/pg-config/src/flags.rs`; the retry and
 * business-time helpers mirror `backend-rs/crates/pg-config/src/policies.rs` and
 * `backend-rs/crates/pg-workers/src/lifecycle_workers/calendar.rs` (Libya is UTC+2 with no
 * daylight saving, Sunday to Thursday are business days, and a business day contributes 24
 * business hours).
 */

export interface FlagRules {
    planes: string[];
    allowMerchants: string[];
    denyMerchants: string[];
    rolloutPercent?: number | null;
    startsAt?: string | null;
    endsAt?: string | null;
}

export interface FlagEvaluation {
    enabled: boolean;
    reason:
        | "disabled"
        | "outside_window"
        | "plane_excluded"
        | "merchant_denied"
        | "merchant_allowlisted"
        | "percentage_in"
        | "percentage_out"
        | "percentage_missing_merchant"
        | "default_on";
    bucket?: number;
}

/** FNV-1a 32 over UTF-16 code units, exactly as the Rust evaluator hashes a merchant id. */
export const fnv1a32Utf16 = (value: string): number => {
    let hash = 0x811c9dc5;
    for (let index = 0; index < value.length; index += 1) {
        hash ^= value.charCodeAt(index);
        hash = Math.imul(hash, 0x01000193) >>> 0;
    }
    return hash >>> 0;
};

const parseInstant = (value: string | null | undefined): Date | null => {
    if (!value) return null;
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? null : date;
};

export const evaluateFlag = (
    enabled: boolean,
    rules: FlagRules,
    plane: string,
    merchantId: string | undefined,
    now: Date = new Date(),
): FlagEvaluation => {
    if (!enabled) return { enabled: false, reason: "disabled" };
    const startsAt = parseInstant(rules.startsAt);
    const endsAt = parseInstant(rules.endsAt);
    if ((startsAt && now < startsAt) || (endsAt && now >= endsAt)) {
        return { enabled: false, reason: "outside_window" };
    }
    if (rules.planes.length > 0 && !rules.planes.includes(plane)) {
        return { enabled: false, reason: "plane_excluded" };
    }
    if (merchantId) {
        if (rules.denyMerchants.includes(merchantId)) {
            return { enabled: false, reason: "merchant_denied" };
        }
        if (rules.allowMerchants.includes(merchantId)) {
            return { enabled: true, reason: "merchant_allowlisted" };
        }
        if (rules.rolloutPercent !== null && rules.rolloutPercent !== undefined) {
            const bucket = fnv1a32Utf16(merchantId) % 100;
            const on = bucket < Math.min(100, Math.max(0, rules.rolloutPercent));
            return { enabled: on, reason: on ? "percentage_in" : "percentage_out", bucket };
        }
    } else if (rules.rolloutPercent !== null && rules.rolloutPercent !== undefined) {
        return { enabled: false, reason: "percentage_missing_merchant" };
    }
    return { enabled: true, reason: "default_on" };
};

export const parseCsv = (value: string): string[] =>
    value
        .split(/[,\n]/)
        .map((entry) => entry.trim())
        .filter(Boolean);

export const parseNumberCsv = (value: string): number[] =>
    parseCsv(value).map((entry) => {
        const parsed = Number(entry);
        if (!Number.isFinite(parsed)) throw new Error(`"${entry}" is not a number.`);
        return parsed;
    });

export interface RetryAttemptPreview {
    attempt: number;
    baseMs: number;
    minMs: number;
    maxMs: number;
    cumulativeMinMs: number;
    cumulativeMaxMs: number;
}

export interface RetryPreview {
    attempts: RetryAttemptPreview[];
    totalMinMs: number;
    totalMaxMs: number;
}

/** Retry delays with a symmetric jitter range; the last delay repeats after the array ends. */
export const previewRetryPolicy = (
    delaysMs: number[],
    jitterPct: number,
    maxAttempts: number,
): RetryPreview => {
    if (delaysMs.length === 0) throw new Error("A retry policy needs at least one delay.");
    if (!Number.isFinite(jitterPct)) throw new Error("Jitter must be a number.");
    if (!Number.isInteger(maxAttempts) || maxAttempts < 0) {
        throw new Error("Maximum attempts must be a non-negative integer.");
    }
    const jitter = Math.max(0, jitterPct) / 100;
    let cumulativeMin = 0;
    let cumulativeMax = 0;
    const attempts: RetryAttemptPreview[] = [];
    for (let index = 0; index < maxAttempts; index += 1) {
        const base = Math.max(0, delaysMs[Math.min(index, delaysMs.length - 1)] ?? 0);
        const min = Math.round(base * (1 - jitter));
        const max = Math.round(base * (1 + jitter));
        cumulativeMin += min;
        cumulativeMax += max;
        attempts.push({ attempt: index + 1, baseMs: base, minMs: min, maxMs: max, cumulativeMinMs: cumulativeMin, cumulativeMaxMs: cumulativeMax });
    }
    return { attempts, totalMinMs: cumulativeMin, totalMaxMs: cumulativeMax };
};

export interface SlaPreset {
    domain: string;
    severity: string;
    hours: number;
    businessHours: boolean;
}

export const SLA_PRESETS: SlaPreset[] = [
    { domain: "INCIDENT", severity: "CRITICAL", hours: 4, businessHours: false },
    { domain: "INCIDENT", severity: "HIGH", hours: 12, businessHours: true },
    { domain: "OPERATOR_CASE", severity: "HIGH", hours: 8, businessHours: true },
    { domain: "OPERATOR_CASE", severity: "MEDIUM", hours: 24, businessHours: true },
    { domain: "DISPUTE", severity: "URGENT", hours: 24, businessHours: true },
];

const LIBYA_OFFSET_MS = 2 * 60 * 60 * 1000;
const DAY_MS = 24 * 60 * 60 * 1000;

/** Libya (Africa/Tripoli, UTC+2, no DST): Sunday=0 … Thursday=4 are business days. */
export const isLibyaBusinessDay = (localDate: string, holidays: string[]): boolean => {
    const date = new Date(`${localDate}T00:00:00.000Z`);
    if (Number.isNaN(date.getTime())) throw new Error(`Invalid holiday date "${localDate}".`);
    const weekday = date.getUTCDay();
    return weekday >= 0 && weekday <= 4 && !holidays.includes(localDate);
};

const localDateKey = (localMs: number): string => new Date(localMs).toISOString().slice(0, 10);

const startOfLocalDay = (localMs: number): number => Math.floor(localMs / DAY_MS) * DAY_MS;

export interface SlaDeadline {
    deadline: Date;
    businessHoursConsumed: number;
    skippedDays: string[];
}

/**
 * Add SLA hours. Clock hours add elapsed time. Business hours consume only whole business days
 * (Sunday–Thursday, excluding holiday overrides), matching the worker calendar, so a Thursday
 * 16:00 start with 12 business hours passes Friday and Saturday and ends Sunday 04:00 local.
 */
export const addSlaHours = (
    start: Date,
    hours: number,
    businessHours: boolean,
    holidays: string[] = [],
): SlaDeadline => {
    if (!Number.isFinite(hours) || hours < 0) throw new Error("SLA hours must be a non-negative number.");
    if (!businessHours) {
        return { deadline: new Date(start.getTime() + hours * 3_600_000), businessHoursConsumed: hours, skippedDays: [] };
    }
    let cursor = start.getTime() + LIBYA_OFFSET_MS;
    let remaining = hours * 3_600_000;
    const skipped: string[] = [];
    let guard = 0;
    while (remaining > 0) {
        guard += 1;
        if (guard > 4_000) throw new Error("The business calendar walk exceeded its segment guard.");
        const dayStart = startOfLocalDay(cursor);
        const nextMidnight = dayStart + DAY_MS;
        const dateKey = localDateKey(dayStart);
        if (isLibyaBusinessDay(dateKey, holidays)) {
            const available = nextMidnight - cursor;
            const consumed = Math.min(available, remaining);
            cursor += consumed;
            remaining -= consumed;
        } else {
            if (!skipped.includes(dateKey)) skipped.push(dateKey);
            cursor = nextMidnight;
        }
    }
    return {
        deadline: new Date(cursor - LIBYA_OFFSET_MS),
        businessHoursConsumed: hours,
        skippedDays: skipped,
    };
};

/** Business hours between two instants (full business days count 24 hours). */
export const businessHoursBetween = (start: Date, end: Date, holidays: string[] = []): number => {
    if (end <= start) return 0;
    let cursor = start.getTime() + LIBYA_OFFSET_MS;
    const endLocal = end.getTime() + LIBYA_OFFSET_MS;
    let total = 0;
    let guard = 0;
    while (cursor < endLocal) {
        guard += 1;
        if (guard > 4_000) throw new Error("The business calendar walk exceeded its segment guard.");
        const dayStart = startOfLocalDay(cursor);
        const nextMidnight = dayStart + DAY_MS;
        const segmentEnd = Math.min(nextMidnight, endLocal);
        if (isLibyaBusinessDay(localDateKey(dayStart), holidays)) {
            total += segmentEnd - cursor;
        }
        cursor = segmentEnd;
    }
    return total / 3_600_000;
};
