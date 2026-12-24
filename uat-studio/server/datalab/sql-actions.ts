// Server-side PostgreSQL actions for Data Lab (Sandbox-only, parameterized, transactional).
// Every connection verifies system_execution_plane.plane = 'SANDBOX' inside the transaction.
import { labMerchantId, readSecret } from "../credentials.ts";
import { HttpError } from "../http.ts";
import { redactString } from "../redact.ts";

export const SANDBOX_DB_URL_SECRET = "UAT_SANDBOX_DATABASE_URL";
export const LIVE_RO_DB_URL_SECRET = "UAT_LIVE_READONLY_DATABASE_URL";

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export interface SqlStatement {
  label: string;
  sql: string;
  params: unknown[];
}

export interface SqlActionPreview {
  scope: string;
  plane: string;
  databaseName: string;
  counts: Array<{ label: string; count: number }>;
  target?: Record<string, unknown> | null;
  statements: Array<{ label: string; sql: string }>;
  note?: string;
}

export interface SqlActionResult {
  scope: string;
  plane: string;
  databaseName: string;
  affected: Array<{ label: string; count: number }>;
  target?: Record<string, unknown> | null;
  note?: string;
}

interface SqlClientLike {
  unsafe<T = any>(query: string, params?: unknown[] | Record<string, unknown>): Promise<T & {
    count?: number;
    affectedRows?: number;
  }>;
  begin<T>(fn: (tx: SqlClientLike) => Promise<T>): Promise<T>;
  close(options?: { timeout?: number }): Promise<void>;
}

function sanitizeError(error: unknown): string {
  const raw = error instanceof Error ? error.message : String(error);
  const withoutUrls = raw.replace(/postgres(?:ql)?:\/\/\S+/gi, "<redacted-db-url>");
  return redactString(withoutUrls).slice(0, 500);
}

function openClient(url: string): SqlClientLike {
  const Ctor = (globalThis as unknown as { Bun?: { SQL?: new (u: string, o?: Record<string, unknown>) => SqlClientLike } }).Bun?.SQL;
  if (typeof Ctor !== "function") {
    throw new HttpError(500, "SQL_CLIENT_UNAVAILABLE", "Bun.SQL is unavailable in this runtime.");
  }
  return new Ctor(url, { max: 2, idleTimeout: 5, connectionTimeout: 10 });
}

export function hasSandboxDatabaseUrl(): boolean {
  return readSecret(SANDBOX_DB_URL_SECRET) !== null;
}

export function hasLiveReadonlyDatabaseUrl(): boolean {
  return readSecret(LIVE_RO_DB_URL_SECRET) !== null;
}

function requiredDatabaseUrl(name: string): string {
  const value = readSecret(name);
  if (value === null) {
    throw new HttpError(
      409,
      "DATABASE_CREDENTIAL_MISSING",
      `Missing server credential ${name}. Ask the operator to redeploy UAT Studio with LoadCredential ${name}.`,
    );
  }
  return value;
}

function rowList<T extends Record<string, unknown>>(result: unknown): T[] {
  if (!Array.isArray(result)) return [];
  return result as T[];
}

function writeCount(result: { count?: number; affectedRows?: number; length?: number }): number {
  const affected = Number(result.affectedRows ?? result.count ?? 0);
  if (Number.isFinite(affected) && affected > 0) return affected;
  return Array.isArray(result) ? result.length : 0;
}

async function runQuery<T extends Record<string, unknown>>(
  client: SqlClientLike,
  sql: string,
  params: unknown[] = [],
): Promise<{ rows: T[]; affected: number }> {
  const result = await client.unsafe<T[]>(sql, params);
  const rows = rowList<T>(result);
  return { rows, affected: writeCount(result as { count?: number; affectedRows?: number; length?: number }) };
}

async function assertSandboxPlane(
  client: SqlClientLike,
): Promise<{ plane: string; databaseName: string; dbUser: string }> {
  const { rows } = await runQuery<{ plane: string; database_name: string; db_user: string }>(
    client,
    "SELECT plane::text AS plane, current_database() AS database_name, current_user AS db_user FROM system_execution_plane WHERE id = 1",
  );
  const row = rows[0];
  if (!row || row.plane !== "SANDBOX") {
    throw new HttpError(
      409,
      "LIVE_PLANE_FENCE",
      "Refusing to run: the connected database did not report system_execution_plane.plane = 'SANDBOX'.",
    );
  }
  return { plane: row.plane, databaseName: row.database_name, dbUser: row.db_user };
}

function optionalUuid(value: string | undefined, field: string): string | null {
  const trimmed = (value ?? "").trim();
  if (trimmed.length === 0) return null;
  if (!UUID_RE.test(trimmed)) {
    throw new HttpError(400, "INVALID_PARAMS", `${field} must be a UUID.`);
  }
  return trimmed;
}

function requiredRecordId(value: string | undefined, field = "recordId"): string {
  const trimmed = (value ?? "").trim();
  if (trimmed.length === 0 || trimmed.length > 256 || /[\u0000-\u001f\u007f]/.test(trimmed)) {
    throw new HttpError(400, "INVALID_PARAMS", `${field} is required and must be at most 256 characters.`);
  }
  return trimmed;
}

function param(c: Record<string, string>, name: string): string | undefined {
  return Object.prototype.hasOwnProperty.call(c, name) ? c[name] : undefined;
}

async function withSandbox<T>(
  fn: (tx: SqlClientLike, context: { plane: string; databaseName: string }) => Promise<T>,
  options: { write: boolean; urlSecret?: string },
): Promise<T> {
  const url = requiredDatabaseUrl(options.urlSecret ?? SANDBOX_DB_URL_SECRET);
  const client = openClient(url);
  try {
    if (!options.write) {
      const context = await assertSandboxPlane(client);
      return await fn(client, context);
    }
    return await client.begin(async (tx) => {
      const context = await assertSandboxPlane(tx);
      return fn(tx, context);
    });
  } catch (error) {
    if (error instanceof HttpError) throw error;
    const message = sanitizeError(error);
    if (message.includes("LIVE_PLANE_FENCE")) {
      throw new HttpError(409, "LIVE_PLANE_FENCE", message);
    }
    throw new HttpError(502, "DATABASE_ACTION_FAILED", message);
  } finally {
    try {
      await client.close({ timeout: 2 });
    } catch {
      // Closing a failed connection must not hide the action result.
    }
  }
}

interface ResetSpec {
  scope: string;
  preview: (client: SqlClientLike, params: Record<string, string>) => Promise<SqlActionPreview["counts"]>;
  statements: (params: Record<string, string>) => SqlStatement[];
  note?: string;
}

function countRows<T extends Record<string, unknown>>(rows: T[]): number {
  const value = rows[0]?.count;
  return typeof value === "number" ? value : Number(value ?? 0) || 0;
}

function onboardingSpec(): ResetSpec {
  return {
    scope: "Sandbox onboarding drafts, KYB documents, revalidations and beneficial owners",
    async preview(client, params) {
      const merchantId = optionalUuid(param(params, "merchantId"), "merchantId");
      const filter = merchantId ? "WHERE merchant_id = $1" : "";
      const args = merchantId ? [merchantId] : [];
      const tables = ["join_requests", "kyb_documents", "kyb_revalidation_requests", "beneficial_owners"];
      const counts: SqlActionPreview["counts"] = [];
      for (const table of tables) {
        const { rows } = await runQuery<{ count: number }>(
          client,
          `SELECT count(*)::int AS count FROM ${table} ${filter}`,
          args,
        );
        counts.push({ label: table, count: countRows(rows) });
      }
      return counts;
    },
    statements(params) {
      const merchantId = optionalUuid(param(params, "merchantId"), "merchantId");
      const filter = merchantId ? "WHERE merchant_id = $1" : "";
      const args = merchantId ? [merchantId] : [];
      return [
        { label: "KYB revalidation requests", sql: `DELETE FROM kyb_revalidation_requests ${filter}`, params: args },
        { label: "KYB documents", sql: `DELETE FROM kyb_documents ${filter}`, params: args },
        { label: "Beneficial owners", sql: `DELETE FROM beneficial_owners ${filter}`, params: args },
        { label: "Join requests", sql: `DELETE FROM join_requests ${filter}`, params: args },
      ];
    },
  };
}

function linksPosSpec(): ResetSpec {
  return {
    scope: "Sandbox POS screens/terminals and unused payment links without attempts",
    async preview(client, params) {
      const merchantId = optionalUuid(param(params, "merchantId"), "merchantId");
      const appFilter = merchantId ? "WHERE a.merchant_id = $1" : "";
      const args = merchantId ? [merchantId] : [];
      const counts: SqlActionPreview["counts"] = [];
      const leafRows = merchantId
        ? "WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1)"
        : "";
      for (const [label, sql] of [
        [
          "pos_screens",
          `SELECT count(*)::int AS count FROM pos_screens WHERE pos_id IN (SELECT pt.id FROM pos_terminals pt JOIN applications a ON a.id = pt.application_id ${appFilter})`,
        ],
        [
          "pos_terminals",
          `SELECT count(*)::int AS count FROM pos_terminals ${leafRows}`,
        ],
        [
          "unused_payment_links",
          `SELECT count(*)::int AS count FROM payment_links p ${merchantId ? "JOIN applications a ON a.id = p.application_id" : ""} WHERE p.confirmed_count = 0 AND p.active_locked_count = 0 AND NOT EXISTS (SELECT 1 FROM attempt_groups g WHERE g.link_id = p.id) AND NOT EXISTS (SELECT 1 FROM payment_attempts at WHERE at.link_id = p.id) ${merchantId ? "AND a.merchant_id = $1" : ""}`,
        ],
      ] as const) {
        const { rows } = await runQuery<{ count: number }>(client, sql, args);
        counts.push({ label, count: countRows(rows) });
      }
      return counts;
    },
    statements(params) {
      const merchantId = optionalUuid(param(params, "merchantId"), "merchantId");
      const args = merchantId ? [merchantId] : [];
      return [
        {
          label: "POS screens",
          sql: merchantId
            ? "DELETE FROM pos_screens WHERE pos_id IN (SELECT pt.id FROM pos_terminals pt JOIN applications a ON a.id = pt.application_id WHERE a.merchant_id = $1)"
            : "DELETE FROM pos_screens",
          params: args,
        },
        {
          label: "POS terminals",
          sql: merchantId
            ? "DELETE FROM pos_terminals WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1)"
            : "DELETE FROM pos_terminals",
          params: args,
        },
        {
          label: "Unused payment links",
          sql: merchantId
            ? "DELETE FROM payment_links p USING applications a WHERE p.application_id = a.id AND a.merchant_id = $1 AND p.confirmed_count = 0 AND p.active_locked_count = 0 AND NOT EXISTS (SELECT 1 FROM attempt_groups g WHERE g.link_id = p.id) AND NOT EXISTS (SELECT 1 FROM payment_attempts at WHERE at.link_id = p.id)"
            : "DELETE FROM payment_links p WHERE p.confirmed_count = 0 AND p.active_locked_count = 0 AND NOT EXISTS (SELECT 1 FROM attempt_groups g WHERE g.link_id = p.id) AND NOT EXISTS (SELECT 1 FROM payment_attempts at WHERE at.link_id = p.id)",
          params: args,
        },
      ];
    },
    note: "Payment links with attempts or attempt groups are kept to avoid foreign-key and ledger-reference damage.",
  };
}

function webhooksNotifsSpec(): ResetSpec {
  return {
    scope: "Sandbox merchant webhook deliveries, notifications and inbound webhook events",
    async preview(client, params) {
      const merchantId = optionalUuid(param(params, "merchantId"), "merchantId");
      const args = merchantId ? [merchantId] : [];
      const counts: SqlActionPreview["counts"] = [];
      for (const [label, sql] of [
        [
          "merchant_webhook_deliveries",
          `SELECT count(*)::int AS count FROM merchant_webhook_deliveries ${merchantId ? "WHERE merchant_id = $1" : ""}`,
        ],
        [
          "merchant_webhook_deliveries_v2",
          `SELECT count(*)::int AS count FROM merchant_webhook_deliveries_v2 ${merchantId ? "WHERE merchant_id = $1" : ""}`,
        ],
        [
          "notifications",
          `SELECT count(*)::int AS count FROM notifications ${merchantId ? "WHERE recipient_merchant_id = $1" : ""}`,
        ],
        [
          "notifications_v2",
          `SELECT count(*)::int AS count FROM notifications_v2 ${merchantId ? "WHERE merchant_id = $1" : ""}`,
        ],
        [
          "inbound_events",
          merchantId
            ? "SELECT count(*)::int AS count FROM inbound_events WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)"
            : "SELECT count(*)::int AS count FROM inbound_events",
        ],
        [
          "inbound_events_v2",
          merchantId
            ? "SELECT 0::int AS count"
            : "SELECT count(*)::int AS count FROM inbound_events_v2",
        ],
      ] as const) {
        const { rows } = await runQuery<{ count: number }>(client, sql, args);
        counts.push({ label, count: countRows(rows) });
      }
      return counts;
    },
    statements(params) {
      const merchantId = optionalUuid(param(params, "merchantId"), "merchantId");
      const args = merchantId ? [merchantId] : [];
      const list: SqlStatement[] = [
        {
          label: "Merchant webhook deliveries",
          sql: `DELETE FROM merchant_webhook_deliveries ${merchantId ? "WHERE merchant_id = $1" : ""}`,
          params: args,
        },
        {
          label: "Merchant webhook deliveries v2",
          sql: `DELETE FROM merchant_webhook_deliveries_v2 ${merchantId ? "WHERE merchant_id = $1" : ""}`,
          params: args,
        },
        {
          label: "Notifications",
          sql: `DELETE FROM notifications ${merchantId ? "WHERE recipient_merchant_id = $1" : ""}`,
          params: args,
        },
        {
          label: "Notifications v2",
          sql: `DELETE FROM notifications_v2 ${merchantId ? "WHERE merchant_id = $1" : ""}`,
          params: args,
        },
        {
          label: "Inbound webhook events",
          sql: merchantId
            ? "DELETE FROM inbound_events WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)"
            : "DELETE FROM inbound_events",
          params: args,
        },
        ...(merchantId
          ? []
          : [{ label: "Inbound webhook events v2", sql: "DELETE FROM inbound_events_v2", params: [] }]),
      ];
      return list;
    },
    note: "Inbound events v2 has no merchant column, so merchant-scoped mode leaves v2 rows untouched.",
  };
}

function jobsInquiriesSpec(): ResetSpec {
  return {
    scope: "Sandbox background jobs, inquiry schedules, deadline stages and route health samples",
    async preview(client) {
      const tables = [
        "background_jobs",
        "background_jobs_v2",
        "gateway_inquiry_schedules",
        "deadline_stages",
        "route_health_probes",
        "gateway_health_samples",
      ];
      const counts: SqlActionPreview["counts"] = [];
      for (const table of tables) {
        const { rows } = await runQuery<{ count: number }>(
          client,
          `SELECT count(*)::int AS count FROM ${table}`,
        );
        counts.push({ label: table, count: countRows(rows) });
      }
      return counts;
    },
    statements() {
      return [
        { label: "Background jobs", sql: "DELETE FROM background_jobs", params: [] },
        { label: "Background jobs v2", sql: "DELETE FROM background_jobs_v2", params: [] },
        { label: "Gateway inquiry schedules", sql: "DELETE FROM gateway_inquiry_schedules", params: [] },
        { label: "Deadline stages", sql: "DELETE FROM deadline_stages", params: [] },
        { label: "Route health probes", sql: "DELETE FROM route_health_probes", params: [] },
        { label: "Gateway health samples", sql: "DELETE FROM gateway_health_samples", params: [] },
      ];
    },
  };
}

function academyProgressSpec(): ResetSpec {
  return {
    scope: "Sandbox academy progress JSON and academy certificates",
    async preview(client, params) {
      const userId = optionalUuid(param(params, "userId"), "userId");
      const args = userId ? [userId] : [];
      const { rows: progressRows } = await runQuery<{ count: number }>(
        client,
        `SELECT count(*)::int AS count FROM users WHERE academy_progress_json IS NOT NULL ${userId ? "AND id = $1" : ""}`,
        args,
      );
      const { rows: certRows } = await runQuery<{ count: number }>(
        client,
        `SELECT count(*)::int AS count FROM academy_certificates ${userId ? "WHERE user_id = $1" : ""}`,
        args,
      );
      return [
        { label: "users with academy progress", count: countRows(progressRows) },
        { label: "academy_certificates", count: countRows(certRows) },
      ];
    },
    statements(params) {
      const userId = optionalUuid(param(params, "userId"), "userId");
      const args = userId ? [userId] : [];
      return [
        {
          label: "Clear academy progress JSON",
          sql: `UPDATE users SET academy_progress_json = NULL, updated_at = (now() AT TIME ZONE 'UTC') WHERE academy_progress_json IS NOT NULL ${userId ? "AND id = $1" : ""}`,
          params: args,
        },
        {
          label: "Academy certificates",
          sql: `DELETE FROM academy_certificates ${userId ? "WHERE user_id = $1" : ""}`,
          params: args,
        },
      ];
    },
  };
}

const RESET_SPECS: Record<string, ResetSpec> = {
  "dl-pg-reset-onboarding": onboardingSpec(),
  "dl-pg-reset-links-pos": linksPosSpec(),
  "dl-pg-reset-webhooks-notifs": webhooksNotifsSpec(),
  "dl-pg-reset-jobs-inquiries": jobsInquiriesSpec(),
  "dl-pg-reset-academy-progress": academyProgressSpec(),
};

export function isSqlResetAction(actionId: string): boolean {
  return Object.prototype.hasOwnProperty.call(RESET_SPECS, actionId);
}

export async function previewSqlReset(
  actionId: string,
  params: Record<string, string>,
): Promise<SqlActionPreview> {
  const spec = RESET_SPECS[actionId];
  if (!spec) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown SQL reset action.");
  const statements = spec.statements(params);
  return withSandbox(
    async (client, context) => ({
      scope: spec.scope,
      plane: context.plane,
      databaseName: context.databaseName,
      counts: await spec.preview(client, params),
      statements: statements.map((statement) => ({ label: statement.label, sql: statement.sql })),
      note: spec.note,
    }),
    { write: false },
  );
}

export async function executeSqlReset(
  actionId: string,
  params: Record<string, string>,
): Promise<SqlActionResult> {
  const spec = RESET_SPECS[actionId];
  if (!spec) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown SQL reset action.");
  const statements = spec.statements(params);
  return withSandbox(
    async (tx, context) => {
      const affected: Array<{ label: string; count: number }> = [];
      for (const statement of statements) {
        const result = await runQuery(tx, statement.sql, statement.params);
        affected.push({ label: statement.label, count: result.affected });
      }
      return {
        scope: spec.scope,
        plane: context.plane,
        databaseName: context.databaseName,
        affected,
        note: spec.note,
      };
    },
    { write: true },
  );
}

type ExpiryTargetRow = {
  id?: string;
  key?: string;
  reference?: string;
  subject_type?: string;
  subject_id?: string;
  mode?: string;
  state?: string;
  status?: string;
  expires_at?: unknown;
  grace_expires_at?: unknown;
  ratify_due_at?: unknown;
};

async function findExpiryTarget(
  client: SqlClientLike,
  target: string,
  recordId: string,
): Promise<ExpiryTargetRow | null> {
  if (target === "payment_link") {
    const { rows } = await runQuery<ExpiryTargetRow>(
      client,
      "SELECT id::text AS id, key, state::text AS state, expires_at FROM payment_links WHERE key = $1 OR id::text = $1 LIMIT 1",
      [recordId],
    );
    return rows[0] ?? null;
  }
  if (target === "payment_attempt") {
    const { rows } = await runQuery<ExpiryTargetRow>(
      client,
      "SELECT id::text AS id, reference, status::text AS status, substatus, expires_at, grace_expires_at FROM payment_attempts WHERE id::text = $1 OR reference = $1 LIMIT 1",
      [recordId],
    );
    return rows[0] ?? null;
  }
  const { rows } = await runQuery<ExpiryTargetRow>(
    client,
    "SELECT id::text AS id, subject_type, subject_id, mode::text AS mode, state::text AS state, expires_at FROM approval_requests WHERE id::text = $1 LIMIT 1",
    [recordId],
  );
  return rows[0] ?? null;
}

async function findEmergencyTarget(
  client: SqlClientLike,
  approvalId: string | null,
  merchantId: string,
): Promise<ExpiryTargetRow | null> {
  if (approvalId) {
    const { rows } = await runQuery<ExpiryTargetRow>(
      client,
      "SELECT id::text AS id, subject_type, subject_id, mode::text AS mode, state::text AS state, ratify_due_at, expires_at FROM approval_requests WHERE id::text = $1 AND mode = 'EMERGENCY_RATIFICATION' AND state = 'PENDING_REVIEW' AND checker_user_id IS NULL AND subject_type = 'MERCHANT' LIMIT 1",
      [approvalId],
    );
    return rows[0] ?? null;
  }
  const { rows } = await runQuery<ExpiryTargetRow>(
    client,
    "SELECT id::text AS id, subject_type, subject_id, mode::text AS mode, state::text AS state, ratify_due_at, expires_at FROM approval_requests WHERE mode = 'EMERGENCY_RATIFICATION' AND state = 'PENDING_REVIEW' AND checker_user_id IS NULL AND subject_type = 'MERCHANT' AND subject_id = $1 ORDER BY created_at DESC LIMIT 1",
    [merchantId],
  );
  return rows[0] ?? null;
}

export async function previewBackdateExpiry(
  params: Record<string, string>,
): Promise<SqlActionPreview> {
  const target = (param(params, "target") ?? "payment_link").trim();
  if (!["payment_link", "payment_attempt", "approval_request"].includes(target)) {
    throw new HttpError(400, "INVALID_PARAMS", "target must be payment_link, payment_attempt or approval_request.");
  }
  const recordId = requiredRecordId(param(params, "recordId"));
  return withSandbox(
    async (client, context) => {
      const row = await findExpiryTarget(client, target, recordId);
      let statement: SqlStatement;
      if (target === "payment_link") {
        statement = {
          label: "Backdate payment link expires_at by one minute",
          sql: "UPDATE payment_links SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', updated_at = (now() AT TIME ZONE 'UTC') WHERE (key = $1 OR id::text = $1) AND state = 'PENDING' RETURNING id, key, state::text AS state, expires_at",
          params: [recordId],
        };
      } else if (target === "payment_attempt") {
        statement = {
          label: "Backdate payment attempt expires_at and grace_expires_at by one minute",
          sql: "UPDATE payment_attempts SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', grace_expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', updated_at = (now() AT TIME ZONE 'UTC') WHERE (id::text = $1 OR reference = $1) AND status NOT IN ('SUCCEEDED','FAILED','EXPIRED','CANCELLED','BLOCKED','PARTIALLY_REFUNDED','REFUNDED','DISPUTED') AND (substatus IS NULL OR substatus <> 'AML_HOLD') RETURNING id::text AS id, reference, status::text AS status, expires_at, grace_expires_at",
          params: [recordId],
        };
      } else {
        statement = {
          label: "Backdate standard approval expires_at by one minute",
          sql: "UPDATE approval_requests SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', updated_at = (now() AT TIME ZONE 'UTC') WHERE id::text = $1 AND mode = 'STANDARD' AND state IN ('DRAFT','PENDING_REVIEW') RETURNING id::text AS id, mode::text AS mode, state::text AS state, expires_at",
          params: [recordId],
        };
      }
      return {
        scope: `Sandbox ${target} expiry time shift`,
        plane: context.plane,
        databaseName: context.databaseName,
        counts: [],
        target: row,
        statements: [{ label: statement.label, sql: statement.sql }],
        note: row === null ? "The target record was not found in the Sandbox database." : undefined,
      };
    },
    { write: false },
  );
}

export async function executeBackdateExpiry(
  params: Record<string, string>,
): Promise<SqlActionResult> {
  const target = (param(params, "target") ?? "payment_link").trim();
  if (!["payment_link", "payment_attempt", "approval_request"].includes(target)) {
    throw new HttpError(400, "INVALID_PARAMS", "target must be payment_link, payment_attempt or approval_request.");
  }
  const recordId = requiredRecordId(param(params, "recordId"));
  return withSandbox(
    async (tx, context) => {
      let statement: SqlStatement;
      let scope: string;
      if (target === "payment_link") {
        scope = "Sandbox payment link expiry time shift";
        statement = {
          label: "Backdate payment link expires_at by one minute",
          sql: "UPDATE payment_links SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', updated_at = (now() AT TIME ZONE 'UTC') WHERE (key = $1 OR id::text = $1) AND state = 'PENDING' RETURNING id::text AS id, key, state::text AS state, expires_at",
          params: [recordId],
        };
      } else if (target === "payment_attempt") {
        scope = "Sandbox payment attempt expiry time shift";
        statement = {
          label: "Backdate payment attempt expires_at and grace_expires_at by one minute",
          sql: "UPDATE payment_attempts SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', grace_expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', updated_at = (now() AT TIME ZONE 'UTC') WHERE (id::text = $1 OR reference = $1) AND status NOT IN ('SUCCEEDED','FAILED','EXPIRED','CANCELLED','BLOCKED','PARTIALLY_REFUNDED','REFUNDED','DISPUTED') AND (substatus IS NULL OR substatus <> 'AML_HOLD') RETURNING id::text AS id, reference, status::text AS status, expires_at, grace_expires_at",
          params: [recordId],
        };
      } else {
        scope = "Sandbox standard approval expiry time shift";
        statement = {
          label: "Backdate standard approval expires_at by one minute",
          sql: "UPDATE approval_requests SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute', updated_at = (now() AT TIME ZONE 'UTC') WHERE id::text = $1 AND mode = 'STANDARD' AND state IN ('DRAFT','PENDING_REVIEW') RETURNING id::text AS id, mode::text AS mode, state::text AS state, expires_at",
          params: [recordId],
        };
      }
      const { rows, affected } = await runQuery<Record<string, unknown>>(tx, statement.sql, statement.params);
      if (affected === 0) {
        throw new HttpError(
          409,
          "RECORD_NOT_FOUND_OR_NOT_ELIGIBLE",
          "No eligible Sandbox record matched that id/type, or its state does not allow the time shift.",
        );
      }
      return {
        scope,
        plane: context.plane,
        databaseName: context.databaseName,
        affected: [{ label: statement.label, count: affected }],
        target: rows[0] ?? null,
      };
    },
    { write: true },
  );
}

export async function previewBackdateEmergency(
  params: Record<string, string>,
): Promise<SqlActionPreview> {
  const approvalId = (param(params, "approvalId") ?? "").trim() || null;
  const merchantId =
    optionalUuid(param(params, "merchantId"), "merchantId") ?? labMerchantId();
  if (approvalId && !UUID_RE.test(approvalId)) {
    throw new HttpError(400, "INVALID_PARAMS", "approvalId must be a UUID.");
  }
  return withSandbox(
    async (client, context) => {
      const row = await findEmergencyTarget(client, approvalId, merchantId);
      return {
        scope: "Sandbox emergency approval ratification deadline time shift",
        plane: context.plane,
        databaseName: context.databaseName,
        counts: [],
        target: row,
        statements: [
          {
            label: "Backdate ratify_due_at by 49h and expires_at by 1h",
            sql: "UPDATE approval_requests SET ratify_due_at = (now() AT TIME ZONE 'UTC') - interval '49 hours', expires_at = (now() AT TIME ZONE 'UTC') - interval '1 hour', updated_at = (now() AT TIME ZONE 'UTC') WHERE id = target.id RETURNING id, mode, state, ratify_due_at, expires_at",
          },
        ],
        note:
          row === null
            ? "No pending emergency ratification approval was found for the requested Sandbox merchant/approval id."
            : undefined,
      };
    },
    { write: false },
  );
}

export async function executeBackdateEmergency(
  params: Record<string, string>,
): Promise<SqlActionResult> {
  const approvalId = (param(params, "approvalId") ?? "").trim() || null;
  const merchantId =
    optionalUuid(param(params, "merchantId"), "merchantId") ?? labMerchantId();
  if (approvalId && !UUID_RE.test(approvalId)) {
    throw new HttpError(400, "INVALID_PARAMS", "approvalId must be a UUID.");
  }
  return withSandbox(
    async (tx, context) => {
      const row = await findEmergencyTarget(tx, approvalId, merchantId);
      if (row === null || typeof row.id !== "string") {
        throw new HttpError(
          409,
          "EMERGENCY_APPROVAL_NOT_FOUND",
          "No pending emergency ratification approval matched the requested Sandbox merchant or approval id.",
        );
      }
      const { rows, affected } = await runQuery<Record<string, unknown>>(
        tx,
        "UPDATE approval_requests SET ratify_due_at = (now() AT TIME ZONE 'UTC') - interval '49 hours', expires_at = (now() AT TIME ZONE 'UTC') - interval '1 hour', updated_at = (now() AT TIME ZONE 'UTC') WHERE id = $1::uuid AND mode = 'EMERGENCY_RATIFICATION' AND state = 'PENDING_REVIEW' AND checker_user_id IS NULL RETURNING id::text AS id, subject_type, subject_id, mode::text AS mode, state::text AS state, ratify_due_at, expires_at",
        [row.id],
      );
      if (affected === 0) {
        throw new HttpError(
          409,
          "EMERGENCY_APPROVAL_NOT_ELIGIBLE",
          "The emergency ratification approval is no longer pending or changed state.",
        );
      }
      return {
        scope: "Sandbox emergency approval ratification deadline time shift",
        plane: context.plane,
        databaseName: context.databaseName,
        affected: [{ label: "Approval requests backdated", count: affected }],
        target: rows[0] ?? null,
      };
    },
    { write: true },
  );
}

/** Read-only server-side preflight for SQL/CLI actions: attempts a plane SELECT only. */
export async function checkSandboxDatabasePlane(): Promise<{
  ok: boolean;
  detail: string;
  databaseName?: string;
  dbUser?: string;
}> {
  const url = readSecret(SANDBOX_DB_URL_SECRET);
  if (url === null) {
    return { ok: false, detail: `Missing server credential ${SANDBOX_DB_URL_SECRET}.` };
  }
  const client = openClient(url);
  try {
    const context = await assertSandboxPlane(client);
    return {
      ok: true,
      detail: `Sandbox database ${context.databaseName} reports plane=SANDBOX as ${context.dbUser}.`,
      databaseName: context.databaseName,
      dbUser: context.dbUser,
    };
  } catch (error) {
    const message = error instanceof HttpError ? error.message : sanitizeError(error);
    return { ok: false, detail: message };
  } finally {
    try {
      await client.close({ timeout: 2 });
    } catch {
      // ignore close failure
    }
  }
}

export async function checkLiveReadonlyPlane(): Promise<{
  ok: boolean;
  detail: string;
}> {
  const url = readSecret(LIVE_RO_DB_URL_SECRET);
  if (url === null) {
    return { ok: false, detail: `Missing server credential ${LIVE_RO_DB_URL_SECRET}.` };
  }
  const client = openClient(url);
  try {
    const { rows } = await runQuery<{ plane: string; database_name: string }>(
      client,
      "SELECT plane::text AS plane, current_database() AS database_name FROM system_execution_plane WHERE id = 1",
    );
    const row = rows[0];
    if (!row || row.plane !== "LIVE") {
      return { ok: false, detail: "Live read-only connection did not report plane=LIVE." };
    }
    return { ok: true, detail: `Live read-only database ${row.database_name} reports plane=LIVE.` };
  } catch (error) {
    return { ok: false, detail: sanitizeError(error) };
  } finally {
    try {
      await client.close({ timeout: 2 });
    } catch {
      // ignore close failure
    }
  }
}
