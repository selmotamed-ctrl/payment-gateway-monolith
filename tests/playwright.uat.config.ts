import { defineConfig } from "@playwright/test";

const executablePath = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE || undefined;

/** Runs the L5 Part Wall browser checks against a deployed UAT Studio (no web server). */
export default defineConfig({
    testDir: "./e2e/uat-studio",
    timeout: 60_000,
    expect: { timeout: 10_000 },
    fullyParallel: false,
    workers: 1,
    reporter: [["list"]],
    use: {
        baseURL: process.env.UAT_URL || "http://127.0.0.1:5299",
        headless: true,
        launchOptions: {
            ...(executablePath ? { executablePath } : {}),
            args: ["--no-sandbox"],
        },
        trace: "off",
        screenshot: "only-on-failure",
    },
    projects: [{ name: "chromium" }],
});
