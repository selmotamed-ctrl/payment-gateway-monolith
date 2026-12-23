import { Database } from "bun:sqlite";
import { randomBytes, randomUUID } from "node:crypto";
import { redactString, redactValue } from "./redact.ts";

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
  private readonly db: Database;

  constructor(dbPath: string) {
    this.dbPath = dbPath;
    this.db = new Database(dbPath);
    this.db.exec("PRAGMA journal_mode = WAL;");
    this.db.exec("PRAGMA foreign_keys = ON;");
    this.db.exec(SCHEMA_SQL);
    this.purgeLegacyV1Tables();
    this.db.exec("PRAGMA user_version = 2;");
    this.db
      .prepare("INSERT OR IGNORE INTO uat_schema_meta(key, value) VALUES ('schema_version', '2')")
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

  close(): void {
    this.db.close();
  }
}
