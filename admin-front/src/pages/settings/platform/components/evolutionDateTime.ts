/**
 * Pure date/time helpers for the Evolution editors.
 *
 * The admin UI shows UTC wall-clock values (the backend stores `timestamptz`), so a value entered
 * as `2026-03-01` + `14:30` is sent as `2026-03-01T14:30:00.000Z` — never reinterpreted through
 * the browser's local timezone. The editors use `PgDateInput` (date) plus a time autocomplete;
 * these helpers only convert between that pair and the RFC 3339 strings the API expects.
 */

export type DateTimeParts = { date: string; time: string };

export const EMPTY_DATE_TIME: DateTimeParts = { date: "", time: "" };

const DATE_PATTERN = /^\d{4}-\d{2}-\d{2}$/;
const TIME_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;
const ISO_DATE_TIME = /^(\d{4}-\d{2}-\d{2})[T ](\d{2}:\d{2})(?::\d{2}(?:\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?$/;

/** 15-minute wall-clock slots `00:00` … `23:45`, used by the time autocomplete. */
export const timeOptions = (): string[] => {
    const options: string[] = [];
    for (let minutes = 0; minutes < 24 * 60; minutes += 15) {
        const hour = String(Math.floor(minutes / 60)).padStart(2, "0");
        const minute = String(minutes % 60).padStart(2, "0");
        options.push(`${hour}:${minute}`);
    }
    return options;
};

/** The standard slots plus a stored value that is not on a 15-minute boundary. */
export const timeOptionsWith = (current: string): string[] => {
    const options = timeOptions();
    const value = String(current ?? "").trim();
    if (!TIME_PATTERN.test(value) || options.includes(value)) return options;
    return [...options, value].sort();
};

/** `null` / `""` -> empty parts; RFC 3339 or `YYYY-MM-DDTHH:MM` -> UTC date and time parts. */
export const toDateTimeParts = (value: string | null | undefined): DateTimeParts => {
    const raw = String(value ?? "").trim();
    if (!raw) return { ...EMPTY_DATE_TIME };
    const direct = ISO_DATE_TIME.exec(raw);
    if (direct && (!direct[3] || direct[3] === "Z") && TIME_PATTERN.test(direct[2]!)) {
        return { date: direct[1]!, time: direct[2]! };
    }
    const parsed = new Date(raw);
    if (Number.isNaN(parsed.getTime())) return { ...EMPTY_DATE_TIME };
    return {
        date: parsed.toISOString().slice(0, 10),
        time: parsed.toISOString().slice(11, 16),
    };
};

/**
 * The RFC 3339 string for the entered wall clock, or `null` when no date was chosen.
 * A missing/invalid time falls back to `fallbackTime` (`00:00` for a start, `23:59` for an end).
 */
export const fromDateTimeParts = (
    parts: DateTimeParts,
    fallbackTime = "00:00",
): string | null => {
    const date = String(parts?.date ?? "").trim();
    if (!DATE_PATTERN.test(date)) return null;
    const rawTime = String(parts?.time ?? "").trim();
    const time = TIME_PATTERN.test(rawTime) ? rawTime : fallbackTime;
    const parsed = new Date(`${date}T${time}:00.000Z`);
    if (Number.isNaN(parsed.getTime())) return null;
    // Reject impossible calendar dates (`2026-02-31` would otherwise roll into March).
    if (parsed.toISOString().slice(0, 10) !== date) return null;
    return parsed.toISOString();
};

/** True when both bounds exist and the end is not after the start. */
export const isDateTimeWindowInvalid = (
    fromIso: string | null | undefined,
    toIso: string | null | undefined,
): boolean => {
    if (!fromIso || !toIso) return false;
    const from = new Date(fromIso).getTime();
    const to = new Date(toIso).getTime();
    if (Number.isNaN(from) || Number.isNaN(to)) return false;
    return to <= from;
};

export type OptionalIntegerResult = {
    value: number | null;
    error: "NOT_AN_INTEGER" | "OUT_OF_RANGE" | null;
};

/**
 * Parses an optional whole-number field without ever turning an empty input into `0`.
 * `""` means "leave the field out"; a non-numeric or out-of-range entry is an inline error.
 */
export const parseOptionalInteger = (
    raw: string,
    min?: number,
    max?: number,
): OptionalIntegerResult => {
    const text = String(raw ?? "").trim();
    if (!text) return { value: null, error: null };
    if (!/^-?\d+$/.test(text)) return { value: null, error: "NOT_AN_INTEGER" };
    const value = Number(text);
    if (!Number.isFinite(value) || !Number.isSafeInteger(value)) {
        return { value: null, error: "NOT_AN_INTEGER" };
    }
    if ((min !== undefined && value < min) || (max !== undefined && value > max)) {
        return { value: null, error: "OUT_OF_RANGE" };
    }
    return { value, error: null };
};
