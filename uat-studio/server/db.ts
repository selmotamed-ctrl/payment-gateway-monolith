import { Database } from "bun:sqlite";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import type { StackProfile, StepVerdict } from "../catalog/types.ts";

export const UAT_ROOT = path.resolve(import.meta.dir, "..");
export const REPO_ROOT = path.resolve(UAT_ROOT, "..");

export interface StackUrls {
  adminFront: string;
  merchantFront: string;
  checkoutFront: string;
  fakeRailsFront: string;
  adminApi: string;
  merchantApi: string;
  checkoutApi: string;
  fakeRailsApi: string;
  coreLive: string;
  coreSandbox: string;
  objectStorage: string;
  backupDaemon: string;
  maildev: string;
  postgresHost: string;
  postgresPort: number;
  redisHost: string;
  redisPort: number;
}

export const DEFAULT_STACK_URLS: StackUrls = {
  adminFront: "http://localhost:5101",
  merchantFront: "http://localhost:5102",
  checkoutFront: "http://localhost:5103",
  fakeRailsFront: "http://localhost:5104",
  adminApi: "http://127.0.0.1:4101",
  merchantApi: "http://127.0.0.1:4102",
  checkoutApi: "http://127.0.0.1:4103",
  fakeRailsApi: "http://127.0.0.1:4104",
  coreLive: "https://127.0.0.1:4000",
  coreSandbox: "https://127.0.0.1:4005",
  objectStorage: "https://127.0.0.1:4095",
  backupDaemon: "https://127.0.0.1:4090",
  maildev: "http://127.0.0.1:1080",
  postgresHost: "127.0.0.1",
  postgresPort: 5432,
  redisHost: "127.0.0.1",
  redisPort: 6379,
};

export type DefectSeverity = "CRITICAL" | "HIGH" | "MEDIUM" | "LOW";
export type DefectStatus = "OPEN" | "IN_PROGRESS" | "FIXED" | "WONT_FIX" | "VERIFIED";
export type DefectStack = "BACKEND" | "FRONTEND" | "BOTH";

export interface UatRun {
  id: string;
  name: string;
  testerName: string;
  stackProfile: StackProfile;
  notes: string;
  urls: StackUrls;
  createdAt: string;
  updatedAt: string;
}

export interface StepResultRecord {
  runId: string;
  stepId: string;
  verdict: StepVerdict;
  notes: string;
  evidence: string;
  observedStatus: string;
  durationMinutes: number | null;
  updatedAt: string;
}

export interface CheckResultRecord {
  runId: string;
  stepId: string;
  checkId: string;
  checked: boolean;
  updatedAt: string;
}

export interface DefectRecord {
  id: string;
  runId: string;
  stepId: string | null;
  title: string;
  severity: DefectSeverity;
  stack: DefectStack;
  status: DefectStatus;
  reproNotes: string;
  expectedBehavior: string;
  actualBehavior: string;
  createdAt: string;
  updatedAt: string;
}

export interface ActionLogRecord {
  id: string;
  runId: string;
  actionId: string;
  dryRun: boolean;
  ok: boolean;
  summary: string;
  outputText: string;
  durationMs: number;
  createdAt: string;
}

export interface RunSnapshot {
  formatVersion: 1;
  exportedAt: string;
  run: UatRun;
  stepResults: StepResultRecord[];
  checkResults: CheckResultRecord[];
  defects: DefectRecord[];
  actionLogs: ActionLogRecord[];
}

export interface CreateRunInput {
  id?: string;
  name: string;
  testerName?: string;
  stackProfile?: StackProfile;
  notes?: string;
  urls?: Partial<StackUrls>;
}

export interface UpdateRunInput {
  name?: string;
  testerName?: string;
  stackProfile?: StackProfile;
  notes?: string;
  urls?: Partial<StackUrls>;
}

export interface UpsertStepResultInput {
  verdict?: StepVerdict;
  notes?: string;
  evidence?: string;
  observedStatus?: string;
  durationMinutes?: number | null;
}

export interface CreateDefectInput {
  stepId?: string | null;
  title: string;
  severity?: DefectSeverity;
  stack?: DefectStack;
  status?: DefectStatus;
  reproNotes?: string;
  expectedBehavior?: string;
  actualBehavior?: string;
}

export interface UpdateDefectInput {
  stepId?: string | null;
  title?: string;
  severity?: DefectSeverity;
  stack?: DefectStack;
  status?: DefectStatus;
  reproNotes?: string;
  expectedBehavior?: string;
  actualBehavior?: string;
}

export interface CreateActionLogInput {
  runId: string;
  actionId: string;
  dryRun: boolean;
  ok: boolean;
  summary: string;
  outputText: string;
  durationMs: number;
}

interface RunRow {
  id: string;
  name: string;
  tester_name: string;
  stack_profile: string;
  notes: string;
  urls_json: string;
  created_at: string;
  updated_at: string;
}

interface StepResultRow {
  run_id: string;
  step_id: string;
  verdict: string;
  notes: string;
  evidence: string;
  observed_status: string;
  duration_minutes: number | null;
  updated_at: string;
}

interface CheckResultRow {
  run_id: string;
  step_id: string;
  check_id: string;
  checked: number;
  updated_at: string;
}

interface DefectRow {
  id: string;
  run_id: string;
  step_id: string | null;
  title: string;
  severity: string;
  stack: string;
  status: string;
  repro_notes: string;
  expected_behavior: string;
  actual_behavior: string;
  created_at: string;
  updated_at: string;
}

interface ActionLogRow {
  id: string;
  run_id: string;
  action_id: string;
  dry_run: number;
  ok: number;
  summary: string;
  output_text: string;
  duration_ms: number;
  created_at: string;
}

const VALID_PROFILES = new Set<StackProfile>(["LOCAL", "STAGING", "RELEASE"]);
const VALID_VERDICTS = new Set<StepVerdict>([
  "NOT_STARTED",
  "IN_PROGRESS",
  "PASSED",
  "FAILED",
  "BLOCKED",
  "RUST_501_EXPECTED",
  "SKIPPED",
]);
const VALID_SEVERITIES = new Set<DefectSeverity>(["CRITICAL", "HIGH", "MEDIUM", "LOW"]);
const VALID_STATUSES = new Set<DefectStatus>(["OPEN", "IN_PROGRESS", "FIXED", "WONT_FIX", "VERIFIED"]);
const VALID_STACKS = new Set<DefectStack>(["BACKEND", "FRONTEND", "BOTH"]);

export function normalizeStackProfile(value: unknown): StackProfile {
  if (typeof value === "string" && VALID_PROFILES.has(value as StackProfile)) {
    return value as StackProfile;
  }
  // Legacy rows written before the TypeScript backend was retired ("TS", "RUST",
  // "HYBRID") all describe a local walkthrough of the (now Rust-only) stack.
  return "LOCAL";
}

export function normalizeStepVerdict(value: unknown): StepVerdict {
  if (typeof value === "string" && VALID_VERDICTS.has(value as StepVerdict)) {
    return value as StepVerdict;
  }
  return "NOT_STARTED";
}

export function normalizeDefectSeverity(value: unknown): DefectSeverity {
  if (typeof value === "string" && VALID_SEVERITIES.has(value as DefectSeverity)) {
    return value as DefectSeverity;
  }
  return "MEDIUM";
}

export function normalizeDefectStatus(value: unknown): DefectStatus {
  if (typeof value === "string" && VALID_STATUSES.has(value as DefectStatus)) {
    return value as DefectStatus;
  }
  return "OPEN";
}

export function normalizeDefectStack(value: unknown): DefectStack {
  if (typeof value === "string" && VALID_STACKS.has(value as DefectStack)) {
    return value as DefectStack;
  }
  // Legacy "TS"/"RUST" defect stacks both mean a backend defect.
  if (value === "TS" || value === "RUST") return "BACKEND";
  return "BOTH";
}

export function mergeStackUrls(partial?: Partial<StackUrls> | null): StackUrls {
  const base = { ...DEFAULT_STACK_URLS };
  if (!partial || typeof partial !== "object") return base;

  const stringKeys: Array<
    keyof Omit<StackUrls, "postgresPort" | "redisPort">
  > = [
    "adminFront",
    "merchantFront",
    "checkoutFront",
    "fakeRailsFront",
    "adminApi",
    "merchantApi",
    "checkoutApi",
    "fakeRailsApi",
    "coreLive",
    "coreSandbox",
    "objectStorage",
    "backupDaemon",
    "maildev",
    "postgresHost",
    "redisHost",
  ];

  for (const key of stringKeys) {
    const val = partial[key];
    if (typeof val === "string" && val.trim().length > 0) {
      base[key] = val.trim();
    }
  }

  if (typeof partial.postgresPort === "number" && Number.isFinite(partial.postgresPort) && partial.postgresPort > 0) {
    base.postgresPort = Math.trunc(partial.postgresPort);
  }
  if (typeof partial.redisPort === "number" && Number.isFinite(partial.redisPort) && partial.redisPort > 0) {
    base.redisPort = Math.trunc(partial.redisPort);
  }

  return base;
}

function parseUrlsJson(raw: string): StackUrls {
  try {
    const parsed = JSON.parse(raw) as Partial<StackUrls>;
    return mergeStackUrls(parsed);
  } catch {
    return { ...DEFAULT_STACK_URLS };
  }
}

function mapRunRow(row: RunRow): UatRun {
  return {
    id: row.id,
    name: row.name,
    testerName: row.tester_name,
    stackProfile: normalizeStackProfile(row.stack_profile),
    notes: row.notes,
    urls: parseUrlsJson(row.urls_json),
    createdAt: row.created_at,
    updatedAt: row.updated_at,
  };
}

function mapStepResultRow(row: StepResultRow): StepResultRecord {
  return {
    runId: row.run_id,
    stepId: row.step_id,
    verdict: normalizeStepVerdict(row.verdict),
    notes: row.notes,
    evidence: row.evidence,
    observedStatus: row.observed_status,
    durationMinutes: row.duration_minutes,
    updatedAt: row.updated_at,
  };
}

function mapCheckResultRow(row: CheckResultRow): CheckResultRecord {
  return {
    runId: row.run_id,
    stepId: row.step_id,
    checkId: row.check_id,
    checked: row.checked !== 0,
    updatedAt: row.updated_at,
  };
}

function mapDefectRow(row: DefectRow): DefectRecord {
  return {
    id: row.id,
    runId: row.run_id,
    stepId: row.step_id,
    title: row.title,
    severity: normalizeDefectSeverity(row.severity),
    stack: normalizeDefectStack(row.stack),
    status: normalizeDefectStatus(row.status),
    reproNotes: row.repro_notes,
    expectedBehavior: row.expected_behavior,
    actualBehavior: row.actual_behavior,
    createdAt: row.created_at,
    updatedAt: row.updated_at,
  };
}

function mapActionLogRow(row: ActionLogRow): ActionLogRecord {
  return {
    id: row.id,
    runId: row.run_id,
    actionId: row.action_id,
    dryRun: row.dry_run !== 0,
    ok: row.ok !== 0,
    summary: row.summary,
    outputText: row.output_text,
    durationMs: row.duration_ms,
    createdAt: row.created_at,
  };
}

export class UatStore {
  public readonly dbPath: string;
  private readonly db: Database;

  constructor(dbPath?: string) {
    const resolved =
      dbPath ??
      process.env.UAT_DB_PATH ??
      path.join(UAT_ROOT, "data", "uat-studio.sqlite");

    this.dbPath = resolved;

    if (resolved !== ":memory:") {
      const dir = path.dirname(resolved);
      fs.mkdirSync(dir, { recursive: true });
    }

    this.db = new Database(resolved, { create: true });
    this.initSchema();
    this.seedStarterRunsIfEmpty();
  }

  private initSchema(): void {
    this.db.exec("PRAGMA journal_mode = WAL;");
    this.db.exec("PRAGMA foreign_keys = ON;");
    this.db.exec("PRAGMA busy_timeout = 5000;");

    this.db.exec(`
      CREATE TABLE IF NOT EXISTS uat_runs (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        tester_name TEXT NOT NULL DEFAULT '',
        stack_profile TEXT NOT NULL DEFAULT 'LOCAL',
        notes TEXT NOT NULL DEFAULT '',
        urls_json TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS step_results (
        run_id TEXT NOT NULL,
        step_id TEXT NOT NULL,
        verdict TEXT NOT NULL DEFAULT 'NOT_STARTED',
        notes TEXT NOT NULL DEFAULT '',
        evidence TEXT NOT NULL DEFAULT '',
        observed_status TEXT NOT NULL DEFAULT '',
        duration_minutes INTEGER,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (run_id, step_id),
        FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS check_results (
        run_id TEXT NOT NULL,
        step_id TEXT NOT NULL,
        check_id TEXT NOT NULL,
        checked INTEGER NOT NULL DEFAULT 0,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (run_id, step_id, check_id),
        FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS defects (
        id TEXT PRIMARY KEY,
        run_id TEXT NOT NULL,
        step_id TEXT,
        title TEXT NOT NULL,
        severity TEXT NOT NULL DEFAULT 'MEDIUM',
        stack TEXT NOT NULL DEFAULT 'BOTH',
        status TEXT NOT NULL DEFAULT 'OPEN',
        repro_notes TEXT NOT NULL DEFAULT '',
        expected_behavior TEXT NOT NULL DEFAULT '',
        actual_behavior TEXT NOT NULL DEFAULT '',
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS action_logs (
        id TEXT PRIMARY KEY,
        run_id TEXT NOT NULL,
        action_id TEXT NOT NULL,
        dry_run INTEGER NOT NULL DEFAULT 0,
        ok INTEGER NOT NULL DEFAULT 0,
        summary TEXT NOT NULL DEFAULT '',
        output_text TEXT NOT NULL DEFAULT '',
        duration_ms INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL,
        FOREIGN KEY (run_id) REFERENCES uat_runs(id) ON DELETE CASCADE
      );

      CREATE INDEX IF NOT EXISTS idx_step_results_run ON step_results(run_id);
      CREATE INDEX IF NOT EXISTS idx_check_results_run_step ON check_results(run_id, step_id);
      CREATE INDEX IF NOT EXISTS idx_defects_run ON defects(run_id);
      CREATE INDEX IF NOT EXISTS idx_action_logs_run ON action_logs(run_id, created_at DESC);
    `);
  }

  private seedStarterRunsIfEmpty(): void {
    const countRow = this.db
      .query<{ count: number }, []>("SELECT COUNT(*) AS count FROM uat_runs")
      .get();
    if (countRow && countRow.count > 0) return;

    const now = new Date().toISOString();
    const defaultUrlsJson = JSON.stringify(DEFAULT_STACK_URLS);

    const insert = this.db.prepare(`
      INSERT INTO uat_runs (id, name, tester_name, stack_profile, notes, urls_json, created_at, updated_at)
      VALUES (?, ?, ?, ?, ?, ?, ?, ?)
    `);

    const tx = this.db.transaction(() => {
      insert.run(
        "run-local-default",
        "Rust Stack — Local Full Story Walkthrough",
        "UAT Team",
        "LOCAL",
        "Baseline walkthrough of the Rust/ntex stack (core-rs, admin/merchant/checkout edges, fake-rails-rs, storage & backup daemons) covering all portals, workers, transcripts, and invariants.",
        defaultUrlsJson,
        now,
        now,
      );
      insert.run(
        "run-staging-default",
        "Rust Stack — Staging Release Candidate",
        "UAT Team",
        "STAGING",
        "Release-candidate walkthrough on a staging deployment for side-by-side regression comparison against the local baseline run.",
        defaultUrlsJson,
        now,
        now,
      );
    });

    tx();
  }

  public close(): void {
    this.db.close();
  }

  // ── Runs CRUD ──────────────────────────────────────────────────────────────

  public listRuns(): UatRun[] {
    const rows = this.db
      .query<RunRow, []>("SELECT * FROM uat_runs ORDER BY created_at ASC, id ASC")
      .all();
    return rows.map(mapRunRow);
  }

  public getRun(id: string): UatRun | null {
    const row = this.db
      .query<RunRow, [string]>("SELECT * FROM uat_runs WHERE id = ?")
      .get(id);
    return row ? mapRunRow(row) : null;
  }

  public createRun(input: CreateRunInput): UatRun {
    const now = new Date().toISOString();
    const id = input.id?.trim() || `run-${randomUUID().slice(0, 8)}`;
    const name = input.name.trim() || "Untitled UAT Run";
    const testerName = (input.testerName ?? "").trim();
    const stackProfile = normalizeStackProfile(input.stackProfile);
    const notes = input.notes ?? "";
    const urls = mergeStackUrls(input.urls);

    this.db
      .prepare(`
        INSERT INTO uat_runs (id, name, tester_name, stack_profile, notes, urls_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
      `)
      .run(id, name, testerName, stackProfile, notes, JSON.stringify(urls), now, now);

    return {
      id,
      name,
      testerName,
      stackProfile,
      notes,
      urls,
      createdAt: now,
      updatedAt: now,
    };
  }

  public updateRun(id: string, patch: UpdateRunInput): UatRun | null {
    const existing = this.getRun(id);
    if (!existing) return null;

    const now = new Date().toISOString();
    const name = patch.name !== undefined ? patch.name.trim() || existing.name : existing.name;
    const testerName = patch.testerName !== undefined ? patch.testerName.trim() : existing.testerName;
    const stackProfile =
      patch.stackProfile !== undefined
        ? normalizeStackProfile(patch.stackProfile)
        : existing.stackProfile;
    const notes = patch.notes !== undefined ? patch.notes : existing.notes;
    const urls = patch.urls !== undefined ? mergeStackUrls({ ...existing.urls, ...patch.urls }) : existing.urls;

    this.db
      .prepare(`
        UPDATE uat_runs
        SET name = ?, tester_name = ?, stack_profile = ?, notes = ?, urls_json = ?, updated_at = ?
        WHERE id = ?
      `)
      .run(name, testerName, stackProfile, notes, JSON.stringify(urls), now, id);

    return {
      ...existing,
      name,
      testerName,
      stackProfile,
      notes,
      urls,
      updatedAt: now,
    };
  }

  public deleteRun(id: string): boolean {
    const res = this.db.prepare("DELETE FROM uat_runs WHERE id = ?").run(id);
    return res.changes > 0;
  }

  // ── Step Results CRUD ──────────────────────────────────────────────────────

  public listStepResults(runId: string): StepResultRecord[] {
    const rows = this.db
      .query<StepResultRow, [string]>(
        "SELECT * FROM step_results WHERE run_id = ? ORDER BY step_id ASC",
      )
      .all(runId);
    return rows.map(mapStepResultRow);
  }

  public getStepResult(runId: string, stepId: string): StepResultRecord | null {
    const row = this.db
      .query<StepResultRow, [string, string]>(
        "SELECT * FROM step_results WHERE run_id = ? AND step_id = ?",
      )
      .get(runId, stepId);
    return row ? mapStepResultRow(row) : null;
  }

  public upsertStepResult(
    runId: string,
    stepId: string,
    input: UpsertStepResultInput,
  ): StepResultRecord {
    const existing = this.getStepResult(runId, stepId);
    const now = new Date().toISOString();

    const verdict =
      input.verdict !== undefined
        ? normalizeStepVerdict(input.verdict)
        : (existing?.verdict ?? "NOT_STARTED");
    const notes = input.notes !== undefined ? input.notes : (existing?.notes ?? "");
    const evidence = input.evidence !== undefined ? input.evidence : (existing?.evidence ?? "");
    const observedStatus =
      input.observedStatus !== undefined ? input.observedStatus : (existing?.observedStatus ?? "");
    const durationMinutes =
      input.durationMinutes !== undefined
        ? input.durationMinutes === null
          ? null
          : Math.max(0, Math.trunc(input.durationMinutes))
        : (existing?.durationMinutes ?? null);

    this.db
      .prepare(`
        INSERT INTO step_results (run_id, step_id, verdict, notes, evidence, observed_status, duration_minutes, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(run_id, step_id) DO UPDATE SET
          verdict = excluded.verdict,
          notes = excluded.notes,
          evidence = excluded.evidence,
          observed_status = excluded.observed_status,
          duration_minutes = excluded.duration_minutes,
          updated_at = excluded.updated_at
      `)
      .run(runId, stepId, verdict, notes, evidence, observedStatus, durationMinutes, now);

    this.touchRun(runId, now);

    return {
      runId,
      stepId,
      verdict,
      notes,
      evidence,
      observedStatus,
      durationMinutes,
      updatedAt: now,
    };
  }

  // ── Check Results CRUD ─────────────────────────────────────────────────────

  public listCheckResults(runId: string, stepId?: string): CheckResultRecord[] {
    if (stepId) {
      const rows = this.db
        .query<CheckResultRow, [string, string]>(
          "SELECT * FROM check_results WHERE run_id = ? AND step_id = ? ORDER BY check_id ASC",
        )
        .all(runId, stepId);
      return rows.map(mapCheckResultRow);
    }

    const rows = this.db
      .query<CheckResultRow, [string]>(
        "SELECT * FROM check_results WHERE run_id = ? ORDER BY step_id ASC, check_id ASC",
      )
      .all(runId);
    return rows.map(mapCheckResultRow);
  }

  public setCheckResult(
    runId: string,
    stepId: string,
    checkId: string,
    checked: boolean,
  ): CheckResultRecord {
    const now = new Date().toISOString();
    this.db
      .prepare(`
        INSERT INTO check_results (run_id, step_id, check_id, checked, updated_at)
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(run_id, step_id, check_id) DO UPDATE SET
          checked = excluded.checked,
          updated_at = excluded.updated_at
      `)
      .run(runId, stepId, checkId, checked ? 1 : 0, now);

    this.touchRun(runId, now);

    return {
      runId,
      stepId,
      checkId,
      checked,
      updatedAt: now,
    };
  }

  public bulkSetChecks(
    runId: string,
    stepId: string,
    checkIds: string[],
    checked: boolean,
  ): CheckResultRecord[] {
    const now = new Date().toISOString();
    const stmt = this.db.prepare(`
      INSERT INTO check_results (run_id, step_id, check_id, checked, updated_at)
      VALUES (?, ?, ?, ?, ?)
      ON CONFLICT(run_id, step_id, check_id) DO UPDATE SET
        checked = excluded.checked,
        updated_at = excluded.updated_at
    `);

    const records: CheckResultRecord[] = [];
    const tx = this.db.transaction(() => {
      for (const checkId of checkIds) {
        stmt.run(runId, stepId, checkId, checked ? 1 : 0, now);
        records.push({ runId, stepId, checkId, checked, updatedAt: now });
      }
      this.touchRun(runId, now);
    });

    tx();
    return records;
  }

  // ── Defects CRUD ───────────────────────────────────────────────────────────

  public listDefects(runId: string): DefectRecord[] {
    const rows = this.db
      .query<DefectRow, [string]>(
        "SELECT * FROM defects WHERE run_id = ? ORDER BY created_at DESC, id DESC",
      )
      .all(runId);
    return rows.map(mapDefectRow);
  }

  public getDefect(defectId: string): DefectRecord | null {
    const row = this.db
      .query<DefectRow, [string]>("SELECT * FROM defects WHERE id = ?")
      .get(defectId);
    return row ? mapDefectRow(row) : null;
  }

  public createDefect(runId: string, input: CreateDefectInput): DefectRecord {
    const now = new Date().toISOString();
    const id = `def-${randomUUID().slice(0, 8)}`;
    const stepId = input.stepId?.trim() ? input.stepId.trim() : null;
    const title = input.title.trim() || "Untitled Defect";
    const severity = normalizeDefectSeverity(input.severity);
    const stack = normalizeDefectStack(input.stack);
    const status = normalizeDefectStatus(input.status);
    const reproNotes = input.reproNotes ?? "";
    const expectedBehavior = input.expectedBehavior ?? "";
    const actualBehavior = input.actualBehavior ?? "";

    this.db
      .prepare(`
        INSERT INTO defects (
          id, run_id, step_id, title, severity, stack, status,
          repro_notes, expected_behavior, actual_behavior, created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
      `)
      .run(
        id,
        runId,
        stepId,
        title,
        severity,
        stack,
        status,
        reproNotes,
        expectedBehavior,
        actualBehavior,
        now,
        now,
      );

    this.touchRun(runId, now);

    return {
      id,
      runId,
      stepId,
      title,
      severity,
      stack,
      status,
      reproNotes,
      expectedBehavior,
      actualBehavior,
      createdAt: now,
      updatedAt: now,
    };
  }

  public updateDefect(defectId: string, patch: UpdateDefectInput): DefectRecord | null {
    const existing = this.getDefect(defectId);
    if (!existing) return null;

    const now = new Date().toISOString();
    const stepId =
      patch.stepId !== undefined
        ? patch.stepId?.trim() || null
        : existing.stepId;
    const title =
      patch.title !== undefined ? patch.title.trim() || existing.title : existing.title;
    const severity =
      patch.severity !== undefined ? normalizeDefectSeverity(patch.severity) : existing.severity;
    const stack =
      patch.stack !== undefined ? normalizeDefectStack(patch.stack) : existing.stack;
    const status =
      patch.status !== undefined ? normalizeDefectStatus(patch.status) : existing.status;
    const reproNotes = patch.reproNotes !== undefined ? patch.reproNotes : existing.reproNotes;
    const expectedBehavior =
      patch.expectedBehavior !== undefined ? patch.expectedBehavior : existing.expectedBehavior;
    const actualBehavior =
      patch.actualBehavior !== undefined ? patch.actualBehavior : existing.actualBehavior;

    this.db
      .prepare(`
        UPDATE defects
        SET step_id = ?, title = ?, severity = ?, stack = ?, status = ?,
            repro_notes = ?, expected_behavior = ?, actual_behavior = ?, updated_at = ?
        WHERE id = ?
      `)
      .run(
        stepId,
        title,
        severity,
        stack,
        status,
        reproNotes,
        expectedBehavior,
        actualBehavior,
        now,
        defectId,
      );

    this.touchRun(existing.runId, now);

    return {
      ...existing,
      stepId,
      title,
      severity,
      stack,
      status,
      reproNotes,
      expectedBehavior,
      actualBehavior,
      updatedAt: now,
    };
  }

  public deleteDefect(defectId: string): boolean {
    const existing = this.getDefect(defectId);
    if (!existing) return false;
    const res = this.db.prepare("DELETE FROM defects WHERE id = ?").run(defectId);
    if (res.changes > 0) {
      this.touchRun(existing.runId, new Date().toISOString());
      return true;
    }
    return false;
  }

  // ── Action Logs ────────────────────────────────────────────────────────────

  public listActionLogs(runId: string, limit = 100): ActionLogRecord[] {
    const safeLimit = Math.max(1, Math.min(500, Math.trunc(limit)));
    const rows = this.db
      .query<ActionLogRow, [string, number]>(
        "SELECT * FROM action_logs WHERE run_id = ? ORDER BY created_at DESC, rowid DESC LIMIT ?",
      )
      .all(runId, safeLimit);
    return rows.map(mapActionLogRow);
  }

  public logAction(input: CreateActionLogInput): ActionLogRecord {
    const now = new Date().toISOString();
    const id = `act-${randomUUID().slice(0, 8)}`;
    const durationMs = Math.max(0, Math.trunc(input.durationMs));

    this.db
      .prepare(`
        INSERT INTO action_logs (id, run_id, action_id, dry_run, ok, summary, output_text, duration_ms, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
      `)
      .run(
        id,
        input.runId,
        input.actionId,
        input.dryRun ? 1 : 0,
        input.ok ? 1 : 0,
        input.summary,
        input.outputText,
        durationMs,
        now,
      );

    return {
      id,
      runId: input.runId,
      actionId: input.actionId,
      dryRun: input.dryRun,
      ok: input.ok,
      summary: input.summary,
      outputText: input.outputText,
      durationMs,
      createdAt: now,
    };
  }

  // ── Snapshot Export & Import ───────────────────────────────────────────────

  public exportRunSnapshot(runId: string): RunSnapshot | null {
    const run = this.getRun(runId);
    if (!run) return null;

    return {
      formatVersion: 1,
      exportedAt: new Date().toISOString(),
      run,
      stepResults: this.listStepResults(runId),
      checkResults: this.listCheckResults(runId),
      defects: this.listDefects(runId),
      actionLogs: this.listActionLogs(runId, 500),
    };
  }

  public importRunSnapshot(
    snapshot: RunSnapshot,
    overrides?: { name?: string; testerName?: string },
  ): UatRun {
    const now = new Date().toISOString();
    const newRunId = `run-imp-${randomUUID().slice(0, 8)}`;
    const sourceRun = snapshot.run;

    const runName =
      overrides?.name?.trim() ||
      `${sourceRun.name.trim() || "Imported Run"} (Imported)`;
    const testerName =
      overrides?.testerName !== undefined
        ? overrides.testerName.trim()
        : (sourceRun.testerName ?? "").trim();
    const stackProfile = normalizeStackProfile(sourceRun.stackProfile);
    const notes = sourceRun.notes ?? "";
    const urls = mergeStackUrls(sourceRun.urls);

    const insertRun = this.db.prepare(`
      INSERT INTO uat_runs (id, name, tester_name, stack_profile, notes, urls_json, created_at, updated_at)
      VALUES (?, ?, ?, ?, ?, ?, ?, ?)
    `);

    const insertStep = this.db.prepare(`
      INSERT INTO step_results (run_id, step_id, verdict, notes, evidence, observed_status, duration_minutes, updated_at)
      VALUES (?, ?, ?, ?, ?, ?, ?, ?)
    `);

    const insertCheck = this.db.prepare(`
      INSERT INTO check_results (run_id, step_id, check_id, checked, updated_at)
      VALUES (?, ?, ?, ?, ?)
    `);

    const insertDefect = this.db.prepare(`
      INSERT INTO defects (
        id, run_id, step_id, title, severity, stack, status,
        repro_notes, expected_behavior, actual_behavior, created_at, updated_at
      )
      VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    `);

    const insertLog = this.db.prepare(`
      INSERT INTO action_logs (id, run_id, action_id, dry_run, ok, summary, output_text, duration_ms, created_at)
      VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
    `);

    const tx = this.db.transaction(() => {
      insertRun.run(
        newRunId,
        runName,
        testerName,
        stackProfile,
        notes,
        JSON.stringify(urls),
        now,
        now,
      );

      for (const s of snapshot.stepResults ?? []) {
        if (!s || typeof s.stepId !== "string" || !s.stepId.trim()) continue;
        insertStep.run(
          newRunId,
          s.stepId.trim(),
          normalizeStepVerdict(s.verdict),
          s.notes ?? "",
          s.evidence ?? "",
          s.observedStatus ?? "",
          typeof s.durationMinutes === "number" ? Math.max(0, Math.trunc(s.durationMinutes)) : null,
          s.updatedAt || now,
        );
      }

      for (const c of snapshot.checkResults ?? []) {
        if (!c || typeof c.stepId !== "string" || typeof c.checkId !== "string") continue;
        insertCheck.run(
          newRunId,
          c.stepId.trim(),
          c.checkId.trim(),
          c.checked ? 1 : 0,
          c.updatedAt || now,
        );
      }

      for (const d of snapshot.defects ?? []) {
        if (!d || typeof d.title !== "string") continue;
        insertDefect.run(
          `def-${randomUUID().slice(0, 8)}`,
          newRunId,
          d.stepId?.trim() || null,
          d.title.trim() || "Untitled Defect",
          normalizeDefectSeverity(d.severity),
          normalizeDefectStack(d.stack),
          normalizeDefectStatus(d.status),
          d.reproNotes ?? "",
          d.expectedBehavior ?? "",
          d.actualBehavior ?? "",
          d.createdAt || now,
          d.updatedAt || now,
        );
      }

      for (const l of snapshot.actionLogs ?? []) {
        if (!l || typeof l.actionId !== "string") continue;
        insertLog.run(
          `act-${randomUUID().slice(0, 8)}`,
          newRunId,
          l.actionId.trim(),
          l.dryRun ? 1 : 0,
          l.ok ? 1 : 0,
          l.summary ?? "",
          l.outputText ?? "",
          typeof l.durationMs === "number" ? Math.max(0, Math.trunc(l.durationMs)) : 0,
          l.createdAt || now,
        );
      }
    });

    tx();

    return {
      id: newRunId,
      name: runName,
      testerName,
      stackProfile,
      notes,
      urls,
      createdAt: now,
      updatedAt: now,
    };
  }

  private touchRun(runId: string, now: string): void {
    this.db.prepare("UPDATE uat_runs SET updated_at = ? WHERE id = ?").run(now, runId);
  }
}
