import { afterEach, describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { runParityMd } from "./parity-md";

const temps: string[] = [];

const workspace = (): { dir: string; inventory: string; status: string; output: string } => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pg-parity-md-"));
  temps.push(dir);
  const inventory = path.join(dir, "inventory");
  fs.mkdirSync(inventory, { recursive: true });
  fs.writeFileSync(
    path.join(inventory, "routes.json"),
    JSON.stringify([
      { method: "GET", fullPath: "/health", file: "index.ts", line: 1 },
      { method: "POST", fullPath: "/internal/admin/reports", file: "admin.ts", line: 2 },
    ]),
  );
  fs.writeFileSync(path.join(inventory, "edge-routes.json"), JSON.stringify([]));
  return {
    dir,
    inventory,
    status: path.join(dir, "status.json"),
    output: path.join(dir, "PARITY.md"),
  };
};

afterEach(() => {
  while (temps.length > 0) {
    fs.rmSync(temps.pop()!, { recursive: true, force: true });
  }
});

describe("parity-md ledger", () => {
  test("seeds missing routes as todo and writes a gated table", () => {
    const files = workspace();
    const seeded = runParityMd({
      inventoryDir: files.inventory,
      statusFile: files.status,
      output: files.output,
      seed: true,
    });
    expect(seeded.rows).toBe(2);
    expect(seeded.counts.todo).toBe(2);
    const ledger = JSON.parse(fs.readFileSync(files.status, "utf8")) as {
      statuses: Record<string, string>;
    };
    expect(ledger.statuses).toEqual({
      "core GET /health": "todo",
      "core POST /internal/admin/reports": "todo",
    });

    const checked = runParityMd({
      inventoryDir: files.inventory,
      statusFile: files.status,
      output: files.output,
      check: true,
    });
    expect(checked.ok).toBe(true);
    expect(fs.readFileSync(files.output, "utf8")).toContain("| `todo` | 2 |");
  });

  test("ported and deferred are distinct and a deferred route needs a note", () => {
    const files = workspace();
    runParityMd({
      inventoryDir: files.inventory,
      statusFile: files.status,
      output: files.output,
      seed: true,
    });
    const ledger = JSON.parse(fs.readFileSync(files.status, "utf8")) as {
      statuses: Record<string, string>;
      notes: Record<string, string>;
    };
    ledger.statuses["core GET /health"] = "ported";
    ledger.statuses["core POST /internal/admin/reports"] = "deferred";
    fs.writeFileSync(files.status, JSON.stringify(ledger, null, 2));

    expect(() =>
      runParityMd({
        inventoryDir: files.inventory,
        statusFile: files.status,
        output: files.output,
        check: true,
      }),
    ).toThrow(/deferred but has no note/);

    ledger.notes["core POST /internal/admin/reports"] = "write path needs the audit worker";
    fs.writeFileSync(files.status, JSON.stringify(ledger, null, 2));
    runParityMd({
      inventoryDir: files.inventory,
      statusFile: files.status,
      output: files.output,
      write: true,
    });
    const table = fs.readFileSync(files.output, "utf8");
    expect(table).toContain("| `ported` | 1 |");
    expect(table).toContain("| `deferred` | 1 |");
    expect(table).toContain("write path needs the audit worker");
    expect(() =>
      runParityMd({
        inventoryDir: files.inventory,
        statusFile: files.status,
        output: files.output,
        check: true,
        strict: true,
      }),
    ).not.toThrow();
  });

  test("check fails when the generated table is stale", () => {
    const files = workspace();
    runParityMd({
      inventoryDir: files.inventory,
      statusFile: files.status,
      output: files.output,
      seed: true,
    });
    fs.appendFileSync(files.output, "\nstale edit\n");
    expect(() =>
      runParityMd({
        inventoryDir: files.inventory,
        statusFile: files.status,
        output: files.output,
        check: true,
      }),
    ).toThrow(/out of date/);
  });
});
