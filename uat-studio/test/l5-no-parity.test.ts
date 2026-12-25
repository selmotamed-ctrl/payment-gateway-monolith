import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");

const BANNED = [
  "RustParityStatus",
  "RUST_501",
  "RUST-501",
  'kind: "PARITY"',
  "deviationIds",
  "rustParity",
  "compareRunsParity",
  "parityRunner",
  "RUST_DEVIATIONS",
  "AML & Compliance",
  "DEV-",
  "18 acts",
  "80 steps",
  "550 checks",
  "27 Data Lab",
  "localhost:5101",
  "localhost:5102",
  "localhost:5103",
  "localhost:5104",
] as const;

const OLD_FILES = [
  "catalog/index.ts",
  "catalog/acts-01-04.ts",
  "catalog/acts-05-06.ts",
  "catalog/act-07-integration.ts",
  "catalog/acts-08-11.ts",
  "catalog/acts-12-15.ts",
  "catalog/act-16-evolution.ts",
  "catalog/acts-17-18.ts",
  "server/db.ts",
  "server/dataControl.ts",
  "server/parityRunner.ts",
  "server/stackProbe.ts",
  "test/catalog.test.ts",
  "test/server.test.ts",
  "web/src/api.legacy.ts",
  "web/src/views/DashboardView.ts",
  "web/src/views/StoryView.ts",
  "web/src/views/DataLabView.ts",
  "web/src/views/CoverageView.ts",
  "web/src/views/ExportView.ts",
] as const;

function walkFiles(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === "dist" || entry.name === "test") continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) walkFiles(full, out);
    else if (entry.isFile()) out.push(full);
  }
  return out;
}

const scanned = [
  ...walkFiles(join(root, "server")),
  ...walkFiles(join(root, "catalog")),
  ...walkFiles(join(root, "web/src")),
  join(root, "README.md"),
  join(root, "package.json"),
];

describe("WP-13 no legacy UAT parity or old artifacts remain", () => {
  test("active UAT server, catalog, web source, README and package.json contain no banned strings", () => {
    expect(scanned.length).toBeGreaterThan(20);
    const failures: string[] = [];
    for (const file of scanned) {
      const text = readFileSync(file, "utf8");
      for (const banned of BANNED) {
        if (text.includes(banned)) failures.push(`${file.slice(root.length + 1)} contains ${JSON.stringify(banned)}`);
      }
    }
    expect(failures).toEqual([]);
  });

  test("old catalog, server, test, view and legacy web files are absent", () => {
    const present = OLD_FILES.filter((rel) => existsSync(join(root, rel)));
    expect(present).toEqual([]);
  });

  test("catalog contains l5 plus v3 catalog files/manifest and no acts-*.ts files remain", () => {
    const v3Files = new Set([
      "ui-surface-manifest.json",
      "types.ts",
      "coverage.ts",
      "terms.ts",
      "recipes.ts",
      "path.ts",
      "providers.ts",
      "datalab.ts",
      "runners.ts",
      "verifiers.ts",
      "verifiers-v3.ts",
      "gate.ts",
      "content",
    ]);
    const entries = readdirSync(join(root, "catalog")).sort();
    expect(entries.filter((name) => !v3Files.has(name))).toEqual(["l5"]);
    expect(entries.filter((name) => /^acts?-/.test(name))).toEqual([]);
    expect(statSync(join(root, "catalog/l5/index.ts")).isFile()).toBe(true);
  });
});
