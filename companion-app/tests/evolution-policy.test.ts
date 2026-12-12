import { describe, expect, test } from "vitest";
import {
    addSlaHours,
    businessHoursBetween,
    evaluateFlag,
    fnv1a32Utf16,
    isLibyaBusinessDay,
    previewRetryPolicy,
    SLA_PRESETS,
    type FlagRules,
} from "@/features/tools/engine/evolution";

const rules = (overrides: Partial<FlagRules> = {}): FlagRules => ({
    planes: [],
    allowMerchants: [],
    denyMerchants: [],
    rolloutPercent: null,
    startsAt: null,
    endsAt: null,
    ...overrides,
});

// Libya is UTC+2 with no daylight saving. These instants are built from Libya wall clock.
const libya = (year: number, month: number, day: number, hour: number, minute = 0): Date =>
    new Date(Date.UTC(year, month - 1, day, hour, minute) - 2 * 60 * 60 * 1000);

describe("feature flag evaluation", () => {
    test("the evaluation order matches the core", () => {
        expect(evaluateFlag(false, rules(), "LIVE", "M-100")).toEqual({ enabled: false, reason: "disabled" });
        expect(
            evaluateFlag(true, rules({ startsAt: "2026-12-03T12:00:00Z" }), "LIVE", "M-100", new Date("2026-12-03T11:00:00Z")),
        ).toEqual({ enabled: false, reason: "outside_window" });
        expect(evaluateFlag(true, rules({ planes: ["SANDBOX"] }), "LIVE", "M-100")).toEqual({
            enabled: false,
            reason: "plane_excluded",
        });
        expect(
            evaluateFlag(
                true,
                rules({ allowMerchants: ["M-100"], denyMerchants: ["M-100"], rolloutPercent: 100 }),
                "LIVE",
                "M-100",
            ),
        ).toEqual({ enabled: false, reason: "merchant_denied" });
        expect(
            evaluateFlag(true, rules({ allowMerchants: ["M-100"], rolloutPercent: 0 }), "LIVE", "M-100"),
        ).toEqual({ enabled: true, reason: "merchant_allowlisted" });
        expect(evaluateFlag(true, rules({ rolloutPercent: 95 }), "LIVE", "M-100")).toEqual({
            enabled: true,
            reason: "percentage_in",
            bucket: 90,
        });
        expect(evaluateFlag(true, rules(), "LIVE", "M-100")).toEqual({ enabled: true, reason: "default_on" });
    });

    test("a percentage without a merchant is off, not on", () => {
        expect(evaluateFlag(true, rules({ rolloutPercent: 25 }), "LIVE", undefined)).toEqual({
            enabled: false,
            reason: "percentage_missing_merchant",
        });
    });

    test("the bucket is stable and uses the Rust FNV-1a value", () => {
        expect(fnv1a32Utf16("M-100")).toBe(3547247690);
        expect(fnv1a32Utf16("M-100") % 100).toBe(90);
        expect(fnv1a32Utf16("M-200") % 100).toBe(83);
        expect(fnv1a32Utf16("\u{1F600}") % 100).toBe(72);
        expect(evaluateFlag(true, rules({ rolloutPercent: 91 }), "LIVE", "M-100").enabled).toBe(true);
        expect(evaluateFlag(true, rules({ rolloutPercent: 90 }), "LIVE", "M-100").enabled).toBe(false);
    });
});

describe("retry policy preview", () => {
    test("the last delay repeats and the jitter range is symmetric", () => {
        const preview = previewRetryPolicy([1000, 2000], 10, 3);
        expect(preview.attempts).toHaveLength(3);
        expect(preview.attempts[0]).toEqual({
            attempt: 1,
            baseMs: 1000,
            minMs: 900,
            maxMs: 1100,
            cumulativeMinMs: 900,
            cumulativeMaxMs: 1100,
        });
        expect(preview.attempts[2]?.baseMs).toBe(2000);
        expect(preview.totalMinMs).toBe(900 + 1800 + 1800);
        expect(preview.totalMaxMs).toBe(1100 + 2200 + 2200);
    });

    test("the merchant-webhook seed totals 4,355,000 ms before jitter", () => {
        const preview = previewRetryPolicy([5000, 30000, 120000, 600000, 3600000], 10, 5);
        expect(preview.attempts.reduce((sum, row) => sum + row.baseMs, 0)).toBe(4_355_000);
    });

    test("an empty delay list or a negative attempt count is refused", () => {
        expect(() => previewRetryPolicy([], 10, 5)).toThrow(/at least one delay/);
        expect(() => previewRetryPolicy([1000], 10, -1)).toThrow(/non-negative integer/);
    });
});

describe("Libya business calendar", () => {
    test("Friday and Saturday are not business days; a holiday override is not either", () => {
        expect(isLibyaBusinessDay("2026-12-03", [])).toBe(true); // Thursday
        expect(isLibyaBusinessDay("2026-12-04", [])).toBe(false); // Friday
        expect(isLibyaBusinessDay("2026-12-05", [])).toBe(false); // Saturday
        expect(isLibyaBusinessDay("2026-12-06", [])).toBe(true); // Sunday
        expect(isLibyaBusinessDay("2026-12-06", ["2026-12-06"])).toBe(false);
    });

    test("12 business hours from Thursday 16:00 end on Sunday 04:00", () => {
        const start = libya(2026, 12, 3, 16, 0);
        const result = addSlaHours(start, 12, true);
        expect(result.skippedDays).toEqual(["2026-12-04", "2026-12-05"]);
        expect(result.deadline.toISOString()).toBe(libya(2026, 12, 6, 4, 0).toISOString());
        expect(businessHoursBetween(start, result.deadline)).toBe(12);
    });

    test("a holiday override skips the next business day", () => {
        const start = libya(2026, 12, 3, 16, 0);
        const result = addSlaHours(start, 12, true, ["2026-12-06"]);
        expect(result.skippedDays).toEqual(["2026-12-04", "2026-12-05", "2026-12-06"]);
        expect(result.deadline.toISOString()).toBe(libya(2026, 12, 7, 4, 0).toISOString());
    });

    test("24 business hours consume two full business days", () => {
        const start = libya(2026, 12, 3, 16, 0);
        const result = addSlaHours(start, 24, true);
        expect(result.deadline.toISOString()).toBe(libya(2026, 12, 6, 16, 0).toISOString());
        expect(businessHoursBetween(start, result.deadline)).toBe(24);
    });

    test("clock hours ignore the calendar", () => {
        const start = libya(2026, 12, 3, 16, 0);
        expect(addSlaHours(start, 4, false).deadline.toISOString()).toBe(libya(2026, 12, 3, 20, 0).toISOString());
    });

    test("the seeded SLA presets match the core values", () => {
        expect(SLA_PRESETS).toEqual([
            { domain: "INCIDENT", severity: "CRITICAL", hours: 4, businessHours: false },
            { domain: "INCIDENT", severity: "HIGH", hours: 12, businessHours: true },
            { domain: "OPERATOR_CASE", severity: "HIGH", hours: 8, businessHours: true },
            { domain: "OPERATOR_CASE", severity: "MEDIUM", hours: 24, businessHours: true },
            { domain: "DISPUTE", severity: "URGENT", hours: 24, businessHours: true },
        ]);
    });
});
