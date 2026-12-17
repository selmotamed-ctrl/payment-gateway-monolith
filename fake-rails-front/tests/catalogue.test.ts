import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { appCatalogue } from "../src/constants/i18nCatalogue";
import {
  ACCOUNT_STATUS_KEYS,
  AUTH_PROFILE_KEYS,
  COLLECTION_MODE_KEYS,
  CREDENTIAL_SCHEME_KEYS,
  CREDENTIAL_STATUS_KEYS,
  DELIVERY_STATE_KEYS,
  FAILURE_MODE_KEYS,
  FAILURE_PHASE_KEYS,
  FEATURE_KEYS,
  INSTRUMENT_TYPE_KEYS,
  PROVIDER_STATUS_KEYS,
  QUICK_PRESET_KEYS,
  SCENARIO_PRESET_KEYS,
  TRANSACTION_STATUS_KEYS,
  collectionModeKey,
  failureModeLabelKey,
  phaseLabelKey,
} from "../src/utils/labels";

const SRC = resolve(import.meta.dir, "..", "src");
const ARABIC = /[\u0600-\u06FF]/;

const walk = (dir: string): string[] => {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...walk(full));
    else if (/\.(ts|tsx)$/.test(entry)) out.push(full);
  }
  return out;
};

const translateKeysInSource = (): Map<string, string[]> => {
  const found = new Map<string, string[]>();
  for (const file of walk(SRC)) {
    if (file.endsWith("i18nCatalogue.ts")) continue;
    const source = readFileSync(file, "utf8");
    for (const match of source.matchAll(/\bt\(\s*"((?:[^"\\]|\\.)*)"/g)) {
      const key = match[1]!;
      if (!found.has(key)) found.set(key, []);
      found.get(key)!.push(file);
    }
    for (const match of source.matchAll(/\bt\(\s*'((?:[^'\\]|\\.)*)'/g)) {
      const key = match[1]!;
      if (!found.has(key)) found.set(key, []);
      found.get(key)!.push(file);
    }
  }
  return found;
};

describe("Fake Rails EN/AR catalogue", () => {
  test("every catalogue entry has distinct Arabic text", () => {
    const bad = Object.entries(appCatalogue).filter(
      ([key, pair]) => pair[0] !== key || !pair[1] || pair[1] === key || !ARABIC.test(pair[1]),
    );
    expect(bad).toEqual([]);
  });

  test("every literal t() key in the portal has an EN/AR entry", () => {
    const used = translateKeysInSource();
    const missing = [...used.keys()].filter((key) => !(key in appCatalogue));
    expect(missing).toEqual([]);
  });

  test("label maps and shared UI labels resolve to catalogue entries", () => {
    const maps = [
      ACCOUNT_STATUS_KEYS,
      AUTH_PROFILE_KEYS,
      COLLECTION_MODE_KEYS,
      CREDENTIAL_SCHEME_KEYS,
      CREDENTIAL_STATUS_KEYS,
      DELIVERY_STATE_KEYS,
      FAILURE_MODE_KEYS,
      FAILURE_PHASE_KEYS,
      FEATURE_KEYS,
      INSTRUMENT_TYPE_KEYS,
      PROVIDER_STATUS_KEYS,
      QUICK_PRESET_KEYS,
      SCENARIO_PRESET_KEYS,
      TRANSACTION_STATUS_KEYS,
    ];
    const missing: string[] = [];
    for (const map of maps) {
      for (const key of Object.values(map)) {
        if (!(key in appCatalogue)) missing.push(key);
      }
    }
    const extras = [
      "Actions",
      "Method",
      "Path",
      "Phase",
      "Operation",
      "Auth",
      "Content types",
      "Provider reference",
      "Delivery status",
      "Save Changes",
      "Theme",
      "Language",
      "System",
      "Light",
      "Dark",
      "No Data Found",
      "There are no items to display",
      "Cancel",
      "Close",
      "Confirm",
      "Overview",
      "Authentication",
      "Endpoints",
      "Lifecycle & FSM",
      "Webhooks",
      "Errors",
      "Testing & chaos",
      "Reconciliation",
      "Examples",
      "Changelog",
      "OpenAPI",
      "AsyncAPI",
      "Emulator",
      "Behaviour",
      "System",
      "Glossary",
      "Quick start",
      "Troubleshooting",
    ];
    for (const key of extras) {
      if (!(key in appCatalogue)) missing.push(key);
    }
    expect(missing).toEqual([]);
    expect(collectionModeKey("otp_pull")).toBe("OTP pull");
    expect(phaseLabelKey("submit")).toBe("Submission phase");
    expect(failureModeLabelKey("http_500_gateway_fault")).toBe("HTTP 500 gateway fault");
  });
});
