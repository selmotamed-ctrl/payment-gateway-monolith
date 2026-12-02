import { describe, expect, it } from "vitest";
import {
    fromDateTimeParts,
    isDateTimeWindowInvalid,
    parseOptionalInteger,
    timeOptionsWith,
    toDateTimeParts,
} from "../evolutionDateTime";

describe("evolutionDateTime", () => {
    it("reads UTC wall-clock parts from RFC 3339 and keeps date-only input", () => {
        expect(toDateTimeParts("2026-03-01T14:30:00.000Z")).toEqual({ date: "2026-03-01", time: "14:30" });
        expect(toDateTimeParts("2026-03-01T14:30")).toEqual({ date: "2026-03-01", time: "14:30" });
        expect(toDateTimeParts(null)).toEqual({ date: "", time: "" });
        expect(toDateTimeParts("not-a-date")).toEqual({ date: "", time: "" });
    });

    it("converts parts to RFC 3339 without shifting into the local timezone", () => {
        expect(fromDateTimeParts({ date: "2026-03-01", time: "14:30" })).toBe("2026-03-01T14:30:00.000Z");
        expect(fromDateTimeParts({ date: "2026-03-01", time: "" })).toBe("2026-03-01T00:00:00.000Z");
        expect(fromDateTimeParts({ date: "2026-03-01", time: "" }, "23:59")).toBe("2026-03-01T23:59:00.000Z");
        expect(fromDateTimeParts({ date: "", time: "14:30" })).toBeNull();
        expect(fromDateTimeParts({ date: "2026-02-31", time: "14:30" })).toBeNull();
        expect(fromDateTimeParts({ date: "2026-03-01", time: "99:99" })).toBe("2026-03-01T00:00:00.000Z");
    });

    it("rejects an end that is not after the start", () => {
        expect(isDateTimeWindowInvalid("2026-03-01T10:00:00.000Z", "2026-03-01T11:00:00.000Z")).toBe(false);
        expect(isDateTimeWindowInvalid("2026-03-01T10:00:00.000Z", "2026-03-01T10:00:00.000Z")).toBe(true);
        expect(isDateTimeWindowInvalid("2026-03-01T11:00:00.000Z", "2026-03-01T10:00:00.000Z")).toBe(true);
        expect(isDateTimeWindowInvalid("2026-03-01T10:00:00.000Z", null)).toBe(false);
    });

    it("keeps an empty optional number empty instead of zeroing it", () => {
        expect(parseOptionalInteger("")).toEqual({ value: null, error: null });
        expect(parseOptionalInteger("   ")).toEqual({ value: null, error: null });
        expect(parseOptionalInteger("0")).toEqual({ value: 0, error: null });
        expect(parseOptionalInteger("42", 1, 100)).toEqual({ value: 42, error: null });
        expect(parseOptionalInteger("1.5")).toEqual({ value: null, error: "NOT_AN_INTEGER" });
        expect(parseOptionalInteger("101", 1, 100)).toEqual({ value: null, error: "OUT_OF_RANGE" });
    });

    it("only adds an off-grid stored time when it is a real HH:MM value", () => {
        expect(timeOptionsWith("14:30")).toContain("14:30");
        expect(timeOptionsWith("14:37")).toContain("14:37");
        expect(timeOptionsWith("14:37").filter((value) => value === "14:37")).toHaveLength(1);
        expect(timeOptionsWith("")).not.toContain("");
        expect(timeOptionsWith("bad")).not.toContain("bad");
    });
});
