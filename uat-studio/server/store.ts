import { isStepStatus } from "../catalog/types.ts";
import { Database } from "bun:sqlite";
import { randomBytes, randomUUID } from "node:crypto";
import { redactString, redactValue } from "./redact.ts";
import type {
  DefectSeverity,
  DefectStatus,
  RunMode,
  StepStatus,
  VerificationStatus,
} from "../catalog/types.ts";

export interface StoredSession {
  id: string;
  csrfToken: string;
  createdAt: string;
  lastSeenAt: string;
}

export interface RecordVerificationInput {
  sessionId: string;
  checkId: string;
  status: string;
  observed: unknown;
  checkedAt?: string;
}

export interface RecordActionInput {
  sessionId: string;
  actionId: string;
  ok: boolean;
  result: unknown;
  summary: string;
  durationMs: number;
  createdAt?: string;
}

export interface ActionLogRow {
  id: string;
  actionId: string;
  result: "PASSED" | "FAILED";
  durationMs: number;
  createdAt: string;
  summary: string;
}

export interface V3RunRow {
  id: string;
  sessionId: string;
  mode: RunMode;
  name: string;
  active: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface V3StepStateRow {
  runId: string;
  stepId: string;
  status: StepStatus;
  notes: string;
  updatedAt: string;
}

export interface V3CheckResultRow {
  id: string;
  runId: string;
  stepId: string;
  checkId: string;
  status: VerificationStatus;
  observed: unknown;
  checkedAt: string;
}

export interface V3ConfirmationRow {
  runId: string;
  stepId: string;
  confirmationId: string;
  checked: boolean;
  updatedAt: string;
}

export interface V3DefectRow {
  id: string;
  runId: string;
  stepId: string | null;
  title: string;
  severity: DefectSeverity;
  status: DefectStatus;
  reproNotes: string;
  expectedBehavior: string;
  actualBehavior: string;
  createdAt: string;
  updatedAt: string;
}

export interface V3ActionLogRow {
  id: string;
  sessionId: string;
  runId: string | null;
  actionId: string;
  dryRun: boolean;
  ok: boolean;
  summary: string;
  result: unknown;
  durationMs: number;
  createdAt: string;
}

export interface V3RunnerLogRow {
  id: string;
  sessionId: string;
  runId: string | null;
  runnerId: string;
  ok: boolean;
  summary: string;
  output: unknown;
  durationMs: number;
  createdAt: string;
}

const SCHEMA_SQL = `
CREATE TABLE IF NOT EXISTS uat_schema_meta(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS uat_sessions(
  id TEXT PRIMARY KEY,
  csrf_token TEXT NOT NULL,
  created_at TEXT NOT NULL,
  last_seen_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS uat_progress(
  session_id TEXT NOT NULL REFERENCES uat_sessions(id) ON DELETE CASCADE,
  screen_id TEXT NOT NULL,
  visited_at TEXT NOT NULL,
  PRIMARY KEY(session_id, screen_id)
);
CREATE TABLE IF NOT EXISTS uat_session_state(
  session_id TEXT PRIMARY KEY REFERENCES uat_sessions(id) ON DELETE CASCADE,
  last_screen TEXT
);
CREATE TABLE IF NOT EXISTS uat_verification_logs(
  id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  check_id TEXT NOT NULL,
  status TEXT NOT NULL,
  observed_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS uat_action_logs(
  id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  action_id TEXT NOT NULL,
  ok INTEGER NOT NULL,
  result TEXT NOT NULL,
  summary TEXT NOT NULL,
  duration_ms INTEGER NOT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS uat_v3_runs(
  id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL REFERENCES uat_sessions(id) ON DELETE CASCADE,
  mode TEXT NOT NULL,
  name TEXT NOT NULL,
  active INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS uat_v3_runs_session_idx ON uat_v3_runs(session_id, active, created_at);
CREATE TABLE IF NOT EXISTS uat_v3_step_state(
  run_id TEXT NOT NULL REFERENCES uat_v3_runs(id) ON DELETE CASCADE,
  step_id TEXT NOT NULL,
  status TEXT NOT NULL,
  notes TEXT NOT NULL DEFAULT '',
  updated_at TEXT NOT NULL,
  PRIMARY KEY(run_id, step_id)
);
CREATE TABLE IF NOT EXISTS uat_v3_check_results(
  id TEXT PRIMARY KEY,
  run_id TEXT NOT NULL REFERENCES uat_v3_runs(id) ON DELETE CASCADE,
  step_id TEXT NOT NULL,
  check_id TEXT NOT NULL,
  status TEXT NOT NULL,
  observed_json TEXT NOT NULL,
  checked_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS uat_v3_check_results_run_idx ON uat_v3_check_results(run_id, step_id, checked_at);
CREATE TABLE IF NOT EXISTS uat_v3_confirmations(
  run_id TEXT NOT NULL REFERENCES uat_v3_runs(id) ON DELETE CASCADE,
  step_id TEXT NOT NULL,
  confirmation_id TEXT NOT NULL,
  checked INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL,
  PRIMARY KEY(run_id, step_id, confirmation_id)
);
CREATE TABLE IF NOT EXISTS uat_v3_defects(
  id TEXT PRIMARY KEY,
  run_id TEXT NOT NULL REFERENCES uat_v3_runs(id) ON DELETE CASCADE,
  step_id TEXT,
  title TEXT NOT NULL,
  severity TEXT NOT NULL DEFAULT 'MEDIUM',
  status TEXT NOT NULL DEFAULT 'OPEN',
  repro_notes TEXT NOT NULL DEFAULT '',
  expected_behavior TEXT NOT NULL DEFAULT '',
  actual_behavior TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS uat_v3_action_logs(
  id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  run_id TEXT REFERENCES uat_v3_runs(id) ON DELETE SET NULL,
  action_id TEXT NOT NULL,
  dry_run INTEGER NOT NULL DEFAULT 0,
  ok INTEGER NOT NULL DEFAULT 0,
  summary TEXT NOT NULL,
  result_json TEXT NOT NULL,
  duration_ms INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS uat_v3_runner_logs(
  id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  run_id TEXT REFERENCES uat_v3_runs(id) ON DELETE SET NULL,
  runner_id TEXT NOT NULL,
  ok INTEGER NOT NULL DEFAULT 0,
  summary TEXT NOT NULL,
  output_json TEXT NOT NULL,
  duration_ms INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);
`;

interface SessionRow {
  id: string;
  csrf_token: string;
  created_at: string;
  last_seen_at: string;
}

interface ProgressRow {
  screen_id: string;
}

interface SessionStateRow {
  last_screen: string | null;
}

interface ActionLogDbRow {
  id: string;
  action_id: string;
  ok: number;
  summary: string;
  duration_ms: number;
  created_at: string;
}

export class UatStore {
  readonly dbPath: string;
  readonly schemaVersion = 3;
  private readonly db: Database;

  constructor(dbPath: string) {
    this.dbPath = dbPath;
    this.db = new Database(dbPath);
    this.db.exec("PRAGMA journal_mode = WAL;");
    this.db.exec("PRAGMA foreign_keys = ON;");
    this.db.exec(SCHEMA_SQL);
    this.purgeLegacyV1Tables();
    this.db.exec("PRAGMA user_version = 3;");
    this.db
      .prepare(
        "INSERT INTO uat_schema_meta(key, value) VALUES ('schema_version', '3') " +
          "ON CONFLICT(key) DO UPDATE SET value = excluded.value",
      )
      .run();
  }

  /**
   * Drop tables left by the retired v1 UAT so old action output (including one-time test
   * tokens) cannot linger beside the v2 tables. VACUUM rebuilds the file without the old pages.
   */
  private purgeLegacyV1Tables(): void {
    const legacyOrder = ["action_logs", "check_results", "step_results", "defects", "uat_runs"];
    const placeholders = legacyOrder.map(() => "?").join(",");
    const present = this.db
      .prepare(`SELECT name FROM sqlite_master WHERE type = 'table' AND name IN (${placeholders})`)
      .all(...legacyOrder) as Array<{ name: string }>;
    if (present.length === 0) return;
    this.db.exec("PRAGMA foreign_keys = OFF;");
    this.db.transaction(() => {
      for (const table of legacyOrder) this.db.exec(`DROP TABLE IF EXISTS ${table};`);
    })();
    this.db.exec("PRAGMA foreign_keys = ON;");
    this.db.exec("PRAGMA wal_checkpoint(TRUNCATE);");
    this.db.exec("VACUUM;");
    this.db.exec("PRAGMA wal_checkpoint(TRUNCATE);");
  }

  createSession(): { id: string; csrfToken: string } {
    const id = randomUUID();
    const csrfToken = randomBytes(32).toString("hex");
    const now = new Date().toISOString();
    this.db
      .prepare(
        "INSERT INTO uat_sessions(id, csrf_token, created_at, last_seen_at) VALUES (?, ?, ?, ?)",
      )
      .run(id, csrfToken, now, now);
    return { id, csrfToken };
  }

  getSession(id: string): StoredSession | null {
    const row = this.db
      .prepare(
        "SELECT id, csrf_token, created_at, last_seen_at FROM uat_sessions WHERE id = ?",
      )
      .get(id) as SessionRow | null;
    if (!row) return null;
    return {
      id: row.id,
      csrfToken: row.csrf_token,
      createdAt: row.created_at,
      lastSeenAt: row.last_seen_at,
    };
  }

  touchSession(id: string): void {
    this.db
      .prepare("UPDATE uat_sessions SET last_seen_at = ? WHERE id = ?")
      .run(new Date().toISOString(), id);
  }

  visit(sessionId: string, screenId: string, nowIso: string): void {
    const insertProgress = this.db.prepare(
      "INSERT INTO uat_progress(session_id, screen_id, visited_at) VALUES (?, ?, ?) " +
        "ON CONFLICT(session_id, screen_id) DO UPDATE SET visited_at = excluded.visited_at",
    );
    const upsertState = this.db.prepare(
      "INSERT INTO uat_session_state(session_id, last_screen) VALUES (?, ?) " +
        "ON CONFLICT(session_id) DO UPDATE SET last_screen = excluded.last_screen",
    );
    this.db.transaction(() => {
      insertProgress.run(sessionId, screenId, nowIso);
      upsertState.run(sessionId, screenId);
    })();
  }

  getProgress(sessionId: string): { visited: string[]; lastScreen: string | null } {
    const visitedRows = this.db
      .prepare(
        "SELECT screen_id FROM uat_progress WHERE session_id = ? ORDER BY visited_at ASC, screen_id ASC",
      )
      .all(sessionId) as ProgressRow[];
    const stateRow = this.db
      .prepare("SELECT last_screen FROM uat_session_state WHERE session_id = ?")
      .get(sessionId) as SessionStateRow | null;
    return {
      visited: visitedRows.map((row) => row.screen_id),
      lastScreen: stateRow?.last_screen ?? null,
    };
  }

  resetProgress(sessionId: string): void {
    const deleteProgress = this.db.prepare("DELETE FROM uat_progress WHERE session_id = ?");
    const deleteState = this.db.prepare("DELETE FROM uat_session_state WHERE session_id = ?");
    this.db.transaction(() => {
      deleteProgress.run(sessionId);
      deleteState.run(sessionId);
    })();
  }

  recordVerification(input: RecordVerificationInput): string {
    const id = randomUUID();
    const checkedAt =
      typeof input.checkedAt === "string" && input.checkedAt.trim()
        ? input.checkedAt
        : new Date().toISOString();
    const observedJson = JSON.stringify(redactValue(input.observed ?? []));
    this.db
      .prepare(
        "INSERT INTO uat_verification_logs(id, session_id, check_id, status, observed_json, created_at) " +
          "VALUES (?, ?, ?, ?, ?, ?)",
      )
      .run(id, input.sessionId, input.checkId, input.status, observedJson, checkedAt);
    return id;
  }

  recordAction(input: RecordActionInput): string {
    const id = randomUUID();
    const createdAt =
      typeof input.createdAt === "string" && input.createdAt.trim()
        ? input.createdAt
        : new Date().toISOString();
    const ok = input.ok ? 1 : 0;
    const safeResult = JSON.stringify(redactValue(input.result ?? null));
    const safeSummary = redactString(String(input.summary ?? ""));
    const durationMs = Number.isFinite(input.durationMs)
      ? Math.max(0, Math.round(input.durationMs))
      : 0;
    this.db
      .prepare(
        "INSERT INTO uat_action_logs(id, session_id, action_id, ok, result, summary, duration_ms, created_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
      )
      .run(id, input.sessionId, input.actionId, ok, safeResult, safeSummary, durationMs, createdAt);
    return id;
  }

  listActionLogs(limit = 25): ActionLogRow[] {
    const rawLimit = Number.isFinite(limit) ? Math.trunc(limit) : 25;
    const clamped = Math.min(100, Math.max(1, rawLimit));
    const rows = this.db
      .prepare(
        "SELECT id, action_id, ok, summary, duration_ms, created_at FROM uat_action_logs " +
          "ORDER BY created_at DESC, rowid DESC LIMIT ?",
      )
      .all(clamped) as ActionLogDbRow[];
    return rows.map((row) => ({
      id: row.id,
      actionId: row.action_id,
      result: row.ok ? "PASSED" : "FAILED",
      durationMs: row.duration_ms,
      createdAt: row.created_at,
      summary: redactString(row.summary),
    }));
  }

  // ---- v3 runs, progress, verifications, confirmations, defects, logs ----------

  private runRow(row: Record<string, unknown>): V3RunRow {
    return {
      id: String(row.id),
      sessionId: String(row.session_id),
      mode: String(row.mode) as RunMode,
      name: String(row.name),
      active: Number(row.active) === 1,
      createdAt: String(row.created_at),
      updatedAt: String(row.updated_at),
    };
  }

  private assertRunOwned(sessionId: string, runId: string): string {
    const row = this.db
      .prepare("SELECT id FROM uat_v3_runs WHERE id = ? AND session_id = ?")
      .get(runId, sessionId) as { id: string } | null;
    if (!row) throw new Error("V3 run not found for this session.");
    return row.id;
  }

  listV3Runs(sessionId: string): V3RunRow[] {
    const rows = this.db
      .prepare(
        "SELECT id, session_id, mode, name, active, created_at, updated_at FROM uat_v3_runs " +
          "WHERE session_id = ? ORDER BY created_at ASC, rowid ASC",
      )
      .all(sessionId) as Array<Record<string, unknown>>;
    return rows.map((row) => this.runRow(row));
  }

  createV3Run(
    sessionId: string,
    input: { mode?: RunMode; name?: string } = {},
  ): V3RunRow {
    const mode = input.mode ?? "LOCAL";
    if (!["LOCAL", "STAGING", "PRE-PROD-RC"].includes(mode)) {
      throw new Error("Invalid run mode.");
    }
    const name = (input.name ?? "").trim() || `${mode} run`;
    if (name.length > 120) throw new Error("Run name is too long.");
    const id = randomUUID();
    const now = new Date().toISOString();
    const hasActive = this.db
      .prepare("SELECT 1 AS present FROM uat_v3_runs WHERE session_id = ? AND active = 1 LIMIT 1")
      .get(sessionId) as { present: number } | null;
    const active = hasActive ? 0 : 1;
    this.db
      .prepare(
        "INSERT INTO uat_v3_runs(id, session_id, mode, name, active, created_at, updated_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?)",
      )
      .run(id, sessionId, mode, name, active, now, now);
    return {
      id,
      sessionId,
      mode,
      name,
      active: active === 1,
      createdAt: now,
      updatedAt: now,
    };
  }

  getActiveV3Run(sessionId: string): V3RunRow | null {
    const row = this.db
      .prepare(
        "SELECT id, session_id, mode, name, active, created_at, updated_at FROM uat_v3_runs " +
          "WHERE session_id = ? AND active = 1 ORDER BY updated_at DESC, rowid DESC LIMIT 1",
      )
      .get(sessionId) as Record<string, unknown> | null;
    return row ? this.runRow(row) : null;
  }

  ensureActiveV3Run(sessionId: string, mode: RunMode = "LOCAL"): V3RunRow {
    return this.getActiveV3Run(sessionId) ?? this.createV3Run(sessionId, { mode });
  }

  activateV3Run(sessionId: string, runId: string): V3RunRow {
    this.assertRunOwned(sessionId, runId);
    const now = new Date().toISOString();
    this.db.transaction(() => {
      this.db
        .prepare("UPDATE uat_v3_runs SET active = 0, updated_at = ? WHERE session_id = ?")
        .run(now, sessionId);
      this.db
        .prepare("UPDATE uat_v3_runs SET active = 1, updated_at = ? WHERE id = ? AND session_id = ?")
        .run(now, runId, sessionId);
    })();
    const row = this.db
      .prepare(
        "SELECT id, session_id, mode, name, active, created_at, updated_at FROM uat_v3_runs WHERE id = ?",
      )
      .get(runId) as Record<string, unknown>;
    return this.runRow(row);
  }

  deleteV3Run(sessionId: string, runId: string): boolean {
    const existing = this.db
      .prepare("SELECT active FROM uat_v3_runs WHERE id = ? AND session_id = ?")
      .get(runId, sessionId) as { active: number } | null;
    if (!existing) return false;
    this.db.transaction(() => {
      this.db.prepare("DELETE FROM uat_v3_runs WHERE id = ? AND session_id = ?").run(runId, sessionId);
      if (Number(existing.active) === 1) {
        const next = this.db
          .prepare(
            "SELECT id FROM uat_v3_runs WHERE session_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1",
          )
          .get(sessionId) as { id: string } | null;
        if (next) {
          this.db
            .prepare("UPDATE uat_v3_runs SET active = 1, updated_at = ? WHERE id = ?")
            .run(new Date().toISOString(), next.id);
        }
      }
    })();
    return true;
  }

  resetV3Run(sessionId: string, runId: string): void {
    this.assertRunOwned(sessionId, runId);
    const now = new Date().toISOString();
    this.db.transaction(() => {
      for (const table of [
        "uat_v3_step_state",
        "uat_v3_check_results",
        "uat_v3_confirmations",
        "uat_v3_defects",
      ]) {
        this.db.prepare(`DELETE FROM ${table} WHERE run_id = ?`).run(runId);
      }
      this.db
        .prepare("DELETE FROM uat_v3_action_logs WHERE run_id = ? AND session_id = ?")
        .run(runId, sessionId);
      this.db
        .prepare("DELETE FROM uat_v3_runner_logs WHERE run_id = ? AND session_id = ?")
        .run(runId, sessionId);
      this.db
        .prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ? AND session_id = ?")
        .run(now, runId, sessionId);
    })();
  }

  setV3StepStatus(
    sessionId: string,
    runId: string,
    stepId: string,
    status: StepStatus,
    notes?: string,
  ): V3StepStateRow {
    this.assertRunOwned(sessionId, runId);
    if (!isStepStatus(status)) {
      throw new Error("Invalid step status.");
    }
    const now = new Date().toISOString();
    const safeNotes = redactString(String(notes ?? ""));
    this.db
      .prepare(
        "INSERT INTO uat_v3_step_state(run_id, step_id, status, notes, updated_at) " +
          "VALUES (?, ?, ?, ?, ?) ON CONFLICT(run_id, step_id) DO UPDATE SET " +
          "status = excluded.status, notes = excluded.notes, updated_at = excluded.updated_at",
      )
      .run(runId, stepId, status, safeNotes, now);
    this.db
      .prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ?")
      .run(now, runId);
    return { runId, stepId, status, notes: safeNotes, updatedAt: now };
  }

  listV3StepStates(sessionId: string, runId: string): V3StepStateRow[] {
    this.assertRunOwned(sessionId, runId);
    const rows = this.db
      .prepare(
        "SELECT run_id, step_id, status, notes, updated_at FROM uat_v3_step_state " +
          "WHERE run_id = ? ORDER BY step_id ASC",
      )
      .all(runId) as Array<Record<string, unknown>>;
    return rows.map((row) => ({
      runId: String(row.run_id),
      stepId: String(row.step_id),
      status: row.status === "not_started" ? "pending" : String(row.status) as StepStatus,
      notes: String(row.notes ?? ""),
      updatedAt: String(row.updated_at),
    }));
  }

  setV3Confirmation(
    sessionId: string,
    runId: string,
    stepId: string,
    confirmationId: string,
    checked: boolean,
  ): V3ConfirmationRow {
    this.assertRunOwned(sessionId, runId);
    const now = new Date().toISOString();
    const value = checked ? 1 : 0;
    this.db
      .prepare(
        "INSERT INTO uat_v3_confirmations(run_id, step_id, confirmation_id, checked, updated_at) " +
          "VALUES (?, ?, ?, ?, ?) ON CONFLICT(run_id, step_id, confirmation_id) DO UPDATE SET " +
          "checked = excluded.checked, updated_at = excluded.updated_at",
      )
      .run(runId, stepId, confirmationId, value, now);
    this.db.prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ?").run(now, runId);
    return {
      runId,
      stepId,
      confirmationId,
      checked: value === 1,
      updatedAt: now,
    };
  }

  listV3Confirmations(sessionId: string, runId: string): V3ConfirmationRow[] {
    this.assertRunOwned(sessionId, runId);
    const rows = this.db
      .prepare(
        "SELECT run_id, step_id, confirmation_id, checked, updated_at FROM uat_v3_confirmations " +
          "WHERE run_id = ? ORDER BY step_id ASC, confirmation_id ASC",
      )
      .all(runId) as Array<Record<string, unknown>>;
    return rows.map((row) => ({
      runId: String(row.run_id),
      stepId: String(row.step_id),
      confirmationId: String(row.confirmation_id),
      checked: Number(row.checked) === 1,
      updatedAt: String(row.updated_at),
    }));
  }

  recordV3Check(
    sessionId: string,
    runId: string,
    input: {
      stepId: string;
      checkId: string;
      status: VerificationStatus;
      observed?: unknown;
      checkedAt?: string;
    },
  ): string {
    this.assertRunOwned(sessionId, runId);
    if (!["PASSED", "FAILED", "BLOCKED", "NOT_VERIFIED"].includes(input.status)) {
      throw new Error("Invalid verification status.");
    }
    const id = randomUUID();
    const checkedAt =
      typeof input.checkedAt === "string" && input.checkedAt.trim()
        ? input.checkedAt
        : new Date().toISOString();
    this.db
      .prepare(
        "INSERT INTO uat_v3_check_results(id, run_id, step_id, check_id, status, observed_json, checked_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?)",
      )
      .run(
        id,
        runId,
        input.stepId,
        input.checkId,
        input.status,
        JSON.stringify(redactValue(input.observed ?? [])),
        checkedAt,
      );
    this.db
      .prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ?")
      .run(checkedAt, runId);
    return id;
  }

  listV3Checks(sessionId: string, runId: string, stepId?: string): V3CheckResultRow[] {
    this.assertRunOwned(sessionId, runId);
    const rows = (
      stepId
        ? this.db
            .prepare(
              "SELECT id, run_id, step_id, check_id, status, observed_json, checked_at " +
                "FROM uat_v3_check_results WHERE run_id = ? AND step_id = ? " +
                "ORDER BY checked_at DESC, rowid DESC",
            )
            .all(runId, stepId)
        : this.db
            .prepare(
              "SELECT id, run_id, step_id, check_id, status, observed_json, checked_at " +
                "FROM uat_v3_check_results WHERE run_id = ? ORDER BY checked_at DESC, rowid DESC",
            )
            .all(runId)
    ) as Array<Record<string, unknown>>;
    return rows.map((row) => ({
      id: String(row.id),
      runId: String(row.run_id),
      stepId: String(row.step_id),
      checkId: String(row.check_id),
      status: String(row.status) as VerificationStatus,
      observed: JSON.parse(String(row.observed_json)) as unknown,
      checkedAt: String(row.checked_at),
    }));
  }

  createV3Defect(
    sessionId: string,
    runId: string,
    input: {
      stepId?: string | null;
      title: string;
      severity?: DefectSeverity;
      status?: DefectStatus;
      reproNotes?: string;
      expectedBehavior?: string;
      actualBehavior?: string;
    },
  ): V3DefectRow {
    this.assertRunOwned(sessionId, runId);
    const title = redactString(String(input.title ?? "").trim()).slice(0, 240);
    if (title.length < 3) throw new Error("Defect title is required.");
    const severity = input.severity ?? "MEDIUM";
    if (!["LOW", "MEDIUM", "HIGH", "CRITICAL"].includes(severity)) throw new Error("Invalid severity.");
    const status = input.status ?? "OPEN";
    if (!["OPEN", "TRIAGED", "FIXED", "WONTFIX"].includes(status)) throw new Error("Invalid defect status.");
    const id = randomUUID();
    const now = new Date().toISOString();
    const stepId = input.stepId ? String(input.stepId) : null;
    const reproNotes = redactString(String(input.reproNotes ?? ""));
    const expectedBehavior = redactString(String(input.expectedBehavior ?? ""));
    const actualBehavior = redactString(String(input.actualBehavior ?? ""));
    this.db
      .prepare(
        "INSERT INTO uat_v3_defects(id, run_id, step_id, title, severity, status, repro_notes, expected_behavior, actual_behavior, created_at, updated_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
      )
      .run(id, runId, stepId, title, severity, status, reproNotes, expectedBehavior, actualBehavior, now, now);
    this.db.prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ?").run(now, runId);
    return {
      id,
      runId,
      stepId,
      title,
      severity,
      status,
      reproNotes,
      expectedBehavior,
      actualBehavior,
      createdAt: now,
      updatedAt: now,
    };
  }

  listV3Defects(sessionId: string, runId: string): V3DefectRow[] {
    this.assertRunOwned(sessionId, runId);
    const rows = this.db
      .prepare(
        "SELECT id, run_id, step_id, title, severity, status, repro_notes, expected_behavior, actual_behavior, created_at, updated_at " +
          "FROM uat_v3_defects WHERE run_id = ? ORDER BY created_at DESC, rowid DESC",
      )
      .all(runId) as Array<Record<string, unknown>>;
    return rows.map((row) => ({
      id: String(row.id),
      runId: String(row.run_id),
      stepId: row.step_id === null ? null : String(row.step_id),
      title: String(row.title),
      severity: String(row.severity) as DefectSeverity,
      status: String(row.status) as DefectStatus,
      reproNotes: String(row.repro_notes ?? ""),
      expectedBehavior: String(row.expected_behavior ?? ""),
      actualBehavior: String(row.actual_behavior ?? ""),
      createdAt: String(row.created_at),
      updatedAt: String(row.updated_at),
    }));
  }

  recordV3Action(
    sessionId: string,
    runId: string | null,
    input: {
      actionId: string;
      dryRun: boolean;
      ok: boolean;
      summary: string;
      result?: unknown;
      durationMs: number;
      createdAt?: string;
    },
  ): V3ActionLogRow {
    if (runId !== null) this.assertRunOwned(sessionId, runId);
    const id = randomUUID();
    const createdAt =
      typeof input.createdAt === "string" && input.createdAt.trim()
        ? input.createdAt
        : new Date().toISOString();
    const summary = redactString(String(input.summary ?? ""));
    const result = redactValue(input.result ?? null);
    const durationMs = Number.isFinite(input.durationMs)
      ? Math.max(0, Math.round(input.durationMs))
      : 0;
    this.db
      .prepare(
        "INSERT INTO uat_v3_action_logs(id, session_id, run_id, action_id, dry_run, ok, summary, result_json, duration_ms, created_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
      )
      .run(
        id,
        sessionId,
        runId,
        input.actionId,
        input.dryRun ? 1 : 0,
        input.ok ? 1 : 0,
        summary,
        JSON.stringify(result),
        durationMs,
        createdAt,
      );
    if (runId !== null) {
      this.db
        .prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ?")
        .run(createdAt, runId);
    }
    return {
      id,
      sessionId,
      runId,
      actionId: input.actionId,
      dryRun: input.dryRun,
      ok: input.ok,
      summary,
      result,
      durationMs,
      createdAt,
    };
  }

  listV3Actions(sessionId: string, limit = 50): V3ActionLogRow[] {
    const rawLimit = Number.isFinite(limit) ? Math.trunc(limit) : 50;
    const clamped = Math.min(200, Math.max(1, rawLimit));
    const rows = this.db
      .prepare(
        "SELECT id, session_id, run_id, action_id, dry_run, ok, summary, result_json, duration_ms, created_at " +
          "FROM uat_v3_action_logs WHERE session_id = ? ORDER BY created_at DESC, rowid DESC LIMIT ?",
      )
      .all(sessionId, clamped) as Array<Record<string, unknown>>;
    return rows.map((row) => ({
      id: String(row.id),
      sessionId: String(row.session_id),
      runId: row.run_id === null ? null : String(row.run_id),
      actionId: String(row.action_id),
      dryRun: Number(row.dry_run) === 1,
      ok: Number(row.ok) === 1,
      summary: redactString(String(row.summary ?? "")),
      result: JSON.parse(String(row.result_json ?? "null")) as unknown,
      durationMs: Number(row.duration_ms ?? 0),
      createdAt: String(row.created_at),
    }));
  }

  recordV3Runner(
    sessionId: string,
    runId: string | null,
    input: {
      runnerId: string;
      ok: boolean;
      summary: string;
      output?: unknown;
      durationMs: number;
      createdAt?: string;
    },
  ): V3RunnerLogRow {
    if (runId !== null) this.assertRunOwned(sessionId, runId);
    const id = randomUUID();
    const createdAt =
      typeof input.createdAt === "string" && input.createdAt.trim()
        ? input.createdAt
        : new Date().toISOString();
    const summary = redactString(String(input.summary ?? ""));
    const output = redactValue(input.output ?? null);
    const durationMs = Number.isFinite(input.durationMs)
      ? Math.max(0, Math.round(input.durationMs))
      : 0;
    this.db
      .prepare(
        "INSERT INTO uat_v3_runner_logs(id, session_id, run_id, runner_id, ok, summary, output_json, duration_ms, created_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
      )
      .run(
        id,
        sessionId,
        runId,
        input.runnerId,
        input.ok ? 1 : 0,
        summary,
        JSON.stringify(output),
        durationMs,
        createdAt,
      );
    if (runId !== null) {
      this.db
        .prepare("UPDATE uat_v3_runs SET updated_at = ? WHERE id = ?")
        .run(createdAt, runId);
    }
    return {
      id,
      sessionId,
      runId,
      runnerId: input.runnerId,
      ok: input.ok,
      summary,
      output,
      durationMs,
      createdAt,
    };
  }

  listV3RunnerLogs(sessionId: string, limit = 50): V3RunnerLogRow[] {
    const rawLimit = Number.isFinite(limit) ? Math.trunc(limit) : 50;
    const clamped = Math.min(200, Math.max(1, rawLimit));
    const rows = this.db
      .prepare(
        "SELECT id, session_id, run_id, runner_id, ok, summary, output_json, duration_ms, created_at " +
          "FROM uat_v3_runner_logs WHERE session_id = ? ORDER BY created_at DESC, rowid DESC LIMIT ?",
      )
      .all(sessionId, clamped) as Array<Record<string, unknown>>;
    return rows.map((row) => ({
      id: String(row.id),
      sessionId: String(row.session_id),
      runId: row.run_id === null ? null : String(row.run_id),
      runnerId: String(row.runner_id),
      ok: Number(row.ok) === 1,
      summary: redactString(String(row.summary ?? "")),
      output: JSON.parse(String(row.output_json ?? "null")) as unknown,
      durationMs: Number(row.duration_ms ?? 0),
      createdAt: String(row.created_at),
    }));
  }

  close(): void {
    this.db.close();
  }
}
