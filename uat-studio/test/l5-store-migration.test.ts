import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createUatServer } from "../server/index.ts";

describe("UAT SQLite legacy v1 cleanup", () => {
  test("opening a v1 database drops legacy tables and removes old token bytes", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-store-"));
    const dbPath = path.join(dir, "uat-studio.sqlite");
    const legacy = new Database(dbPath);
    legacy.exec(`
      CREATE TABLE uat_runs (id TEXT PRIMARY KEY, name TEXT NOT NULL, tester_name TEXT NOT NULL DEFAULT '', stack_profile TEXT NOT NULL DEFAULT 'LOCAL', notes TEXT NOT NULL DEFAULT '', urls_json TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
      CREATE TABLE step_results (run_id TEXT NOT NULL, step_id TEXT NOT NULL, verdict TEXT NOT NULL DEFAULT 'NOT_STARTED', notes TEXT NOT NULL DEFAULT '', evidence TEXT NOT NULL DEFAULT '', observed_status TEXT NOT NULL DEFAULT '', duration_minutes INTEGER, updated_at TEXT NOT NULL, PRIMARY KEY (run_id, step_id), FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE);
      CREATE TABLE check_results (run_id TEXT NOT NULL, step_id TEXT NOT NULL, check_id TEXT NOT NULL, checked INTEGER NOT NULL DEFAULT 0, updated_at TEXT NOT NULL, PRIMARY KEY (run_id, step_id, check_id), FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE);
      CREATE TABLE defects (id TEXT PRIMARY KEY, run_id TEXT NOT NULL, step_id TEXT, title TEXT NOT NULL, severity TEXT NOT NULL DEFAULT 'MEDIUM', stack TEXT NOT NULL DEFAULT 'BOTH', status TEXT NOT NULL DEFAULT 'OPEN', repro_notes TEXT NOT NULL DEFAULT '', expected_behavior TEXT NOT NULL DEFAULT '', actual_behavior TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL, FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE);
      CREATE TABLE action_logs (id TEXT PRIMARY KEY, run_id TEXT NOT NULL, action_id TEXT NOT NULL, dry_run INTEGER NOT NULL DEFAULT 0, ok INTEGER NOT NULL DEFAULT 0, summary TEXT NOT NULL DEFAULT '', output_text TEXT NOT NULL DEFAULT '', duration_ms INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE);
    `);
    legacy.exec(`
      INSERT INTO uat_runs (id, name, urls_json, created_at, updated_at) VALUES ('r1', 'old run', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
      INSERT INTO action_logs (id, run_id, action_id, ok, summary, output_text, duration_ms, created_at) VALUES ('a1', 'r1', 'seed-demo', 1, 'legacy', 'token pg_test_LEGACY_SHOULD_DISAPPEAR', 1, '2026-01-01T00:00:00Z');
    `);
    legacy.close();
    expect(fs.readFileSync(dbPath).includes(Buffer.from("pg_test_LEGACY_SHOULD_DISAPPEAR"))).toBe(true);

    const server = createUatServer({ port: 0, dbPath });
    try {
      const check = new Database(dbPath, { readonly: true });
      const tables = (check.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").all() as Array<{ name: string }>).map((r) => r.name);
      check.close();
      expect(tables).toEqual([
        "uat_action_logs",
        "uat_progress",
        "uat_schema_meta",
        "uat_session_state",
        "uat_sessions",
        "uat_v3_action_logs",
        "uat_v3_check_results",
        "uat_v3_confirmations",
        "uat_v3_defects",
        "uat_v3_runner_logs",
        "uat_v3_runs",
        "uat_v3_step_state",
        "uat_verification_logs",
      ]);
      const res = await fetch(`${server.url}/api/health`);
      const body = (await res.json()) as any;
      expect(body.schemaVersion).toBe(3);
      expect(body.dbPath).toBe(dbPath);
    } finally {
      server.stop();
    }
    expect(fs.readFileSync(dbPath).includes(Buffer.from("pg_test_LEGACY_SHOULD_DISAPPEAR"))).toBe(false);
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
