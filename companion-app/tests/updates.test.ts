import { describe, expect, test } from "vitest";
import { assertBundleNotOlderThanInstalled, resolveBundleUrl } from "@/lib/updates";

describe("content update rollback protection", () => {
    const installed = "2026-11-07T00:00:00.000Z";

    test("an older authenticated bundle is refused, whatever its manifest says", () => {
        expect(() => assertBundleNotOlderThanInstalled(installed, "2026-11-01T00:00:00.000Z")).toThrow(/older than the installed/);
    });

    test("the same or a newer bundle is accepted", () => {
        expect(() => assertBundleNotOlderThanInstalled(installed, installed)).not.toThrow();
        expect(() => assertBundleNotOlderThanInstalled(installed, "2026-11-08T00:00:00.000Z")).not.toThrow();
    });

    test("a bundle without a valid generation date is refused", () => {
        expect(() => assertBundleNotOlderThanInstalled(installed, "")).toThrow(/valid generation date/);
        expect(() => assertBundleNotOlderThanInstalled(installed, "not a date")).toThrow(/valid generation date/);
    });

    test("an unreadable installed date does not block a first update", () => {
        expect(() => assertBundleNotOlderThanInstalled("", "2026-11-08T00:00:00.000Z")).not.toThrow();
    });
});

describe("update bundle URL validation", () => {
    const manifest = "https://updates.example.com/companion/manifest.json";

    test("accepts relative and same-origin HTTPS bundle URLs", () => {
        expect(resolveBundleUrl({ bundleUrl: "bundle.json" }, manifest)).toBe(
            "https://updates.example.com/companion/bundle.json",
        );
        expect(resolveBundleUrl({ bundleUrl: "https://updates.example.com/v2/bundle.json" }, manifest)).toBe(
            "https://updates.example.com/v2/bundle.json",
        );
    });

    test("rejects HTTP downgrades and cross-origin bundle URLs", () => {
        expect(() => resolveBundleUrl({ bundleUrl: "http://updates.example.com/companion/bundle.json" }, manifest)).toThrow(
            /HTTPS/,
        );
        expect(() => resolveBundleUrl({ bundleUrl: "https://evil.example.net/bundle.json" }, manifest)).toThrow(
            /same|origin/,
        );
    });
});
