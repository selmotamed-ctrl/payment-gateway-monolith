import type { VerificationResult } from "./types.ts";
import {
  asArray,
  blockedForResponse,
  evidenceRow,
  failed,
  isRecord,
  isZeroDecimal,
  nonEmptyString,
  numberValue,
  passed,
  shortHttpSummary,
  staticEvidence,
  makeResult,
  type EvidenceRow,
  type VerifierContext,
} from "./support.ts";

const OVERVIEW_TARGET = "/api/v1/admin/system/backups/overview";
const CATALOG_TARGET = "/api/v1/admin/system/backups/catalog?page=1&pageSize=20";
const SUMMARY_TARGET = "/api/v1/admin/object-storage/summary";

function startTime(row: Record<string, unknown>): number {
  const raw = row.startedAt;
  if (typeof raw !== "string") return 0;
  const parsed = Date.parse(raw);
  return Number.isFinite(parsed) ? parsed : 0;
}

function newestRow(
  rows: Record<string, unknown>[],
  predicate: (row: Record<string, unknown>) => boolean,
): Record<string, unknown> | null {
  const matching = rows.filter(predicate);
  if (matching.length === 0) return null;
  matching.sort((a, b) => startTime(b) - startTime(a));
  return matching[0] ?? null;
}

function rowsFrom(value: unknown): Record<string, unknown>[] {
  return asArray(value).filter(isRecord);
}

function drillFromOverviewAndCatalog(
  overview: Record<string, unknown>,
  catalog: Record<string, unknown> | null,
): Record<string, unknown> | null {
  if (isRecord(overview.latestDrill)) return overview.latestDrill;
  const overviewDrills = rowsFrom(overview.drills);
  if (overviewDrills.length > 0) return overviewDrills[0] ?? null;
  if (catalog !== null) {
    const catalogDrills = rowsFrom(catalog.drills);
    if (catalogDrills.length > 0) return catalogDrills[0] ?? null;
  }
  return null;
}

export async function verifyA13VaultSummary(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "a13-vault-summary";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const response = await ctx.clients.verifier.adminGet("/object-storage/summary");
  evidence.push(
    evidenceRow(
      `GET ${SUMMARY_TARGET}`,
      SUMMARY_TARGET,
      response,
      response.ok ? `${shortHttpSummary(response)}; object-storage summary read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, SUMMARY_TARGET, "admin edge", observed, evidence, ctx, SUMMARY_TARGET);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`vault summary ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, SUMMARY_TARGET);
  }
  const body = response.body;
  const health = isRecord(body.health) ? body.health : null;
  const healthOk = health !== null && health.ok === true;
  const mode = health ? nonEmptyString(health.mode) : null;
  const kek = numberValue(body.activeKekVersion);
  const total = numberValue(body.totalObjects);
  const counts = isRecord(body.countsByStatus) ? body.countsByStatus : null;
  const activeCount = counts ? numberValue(counts.ACTIVE) : null;
  const activeLocks = numberValue(body.activeLocksCount);
  const legalHolds = numberValue(body.legalHoldCount);
  const quarantine = numberValue(body.quarantinePendingCount);
  const scrubErrors = numberValue(body.scrubErrorsCount);
  observed.push(
    `health.ok=${String(healthOk)}`,
    `health.mode=${mode ?? "missing"}`,
    `activeKekVersion=${String(kek)}`,
    `totalObjects=${String(total)}`,
    `countsByStatus.ACTIVE=${String(activeCount)}`,
    `activeLocksCount=${String(activeLocks)}`,
    `legalHoldCount=${String(legalHolds)}`,
    `quarantinePendingCount=${String(quarantine)}`,
    `scrubErrorsCount=${String(scrubErrors)}`,
  );
  const ok =
    healthOk &&
    mode === "REMOTE_MTLS" &&
    kek !== null &&
    kek >= 1 &&
    total !== null &&
    total > 0 &&
    activeCount !== null &&
    activeCount === total &&
    legalHolds === 0 &&
    quarantine === 0 &&
    scrubErrors === 0;
  return ok
    ? passed(checkId, observed, evidence, ctx, SUMMARY_TARGET)
    : failed(checkId, observed, evidence, ctx, SUMMARY_TARGET);
}

export async function verifyA13VaultControls(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "a13-vault-controls";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  let ok = true;

  const objectsPath = "/object-storage/objects?page=1&pageSize=5";
  const objectsTarget = `/api/v1/admin${objectsPath}`;
  const objects = await ctx.clients.verifier.adminGet(objectsPath);
  evidence.push(
    evidenceRow(
      `GET ${objectsTarget}`,
      objectsTarget,
      objects,
      objects.ok ? `${shortHttpSummary(objects)}; objects list read` : shortHttpSummary(objects),
    ),
  );
  let blocked = blockedForResponse(objects, checkId, objectsTarget, "admin edge", observed, evidence, ctx, SUMMARY_TARGET);
  if (blocked) return blocked;
  if (!objects.ok || objects.status !== 200 || !isRecord(objects.body) || !Array.isArray(objects.body.objects)) {
    ok = false;
    observed.push(`objects list ${shortHttpSummary(objects)}`);
  } else {
    observed.push(
      `objects HTTP 200 count=${asArray(objects.body.objects).length} total=${String(objects.body.total)}`,
    );
  }

  const logsPath = "/object-storage/access-logs?page=1&pageSize=5";
  const logsTarget = `/api/v1/admin${logsPath}`;
  const accessLogs = await ctx.clients.verifier.adminGet(logsPath);
  evidence.push(
    evidenceRow(
      `GET ${logsTarget}`,
      logsTarget,
      accessLogs,
      accessLogs.ok ? `${shortHttpSummary(accessLogs)}; access logs list read` : shortHttpSummary(accessLogs),
    ),
  );
  blocked = blockedForResponse(accessLogs, checkId, logsTarget, "admin edge", observed, evidence, ctx, SUMMARY_TARGET);
  if (blocked) return blocked;
  if (
    !accessLogs.ok ||
    accessLogs.status !== 200 ||
    !isRecord(accessLogs.body) ||
    !Array.isArray(accessLogs.body.accessLogs)
  ) {
    ok = false;
    observed.push(`access-logs list ${shortHttpSummary(accessLogs)}`);
  } else {
    observed.push(
      `access-logs HTTP 200 count=${asArray(accessLogs.body.accessLogs).length} total=${String(accessLogs.body.total)}`,
    );
  }

  const summary = await ctx.clients.verifier.adminGet("/object-storage/summary");
  evidence.push(
    evidenceRow(
      `GET ${SUMMARY_TARGET}`,
      SUMMARY_TARGET,
      summary,
      summary.ok ? `${shortHttpSummary(summary)}; object-storage summary read` : shortHttpSummary(summary),
    ),
  );
  blocked = blockedForResponse(summary, checkId, SUMMARY_TARGET, "admin edge", observed, evidence, ctx, SUMMARY_TARGET);
  if (blocked) return blocked;
  const legalHolds =
    summary.ok && summary.status === 200 && isRecord(summary.body)
      ? numberValue(summary.body.legalHoldCount)
      : null;
  observed.push(
    `summary legalHoldCount=${String(legalHolds)}`,
    "maintenance and legal-hold routes were not called",
  );
  if (legalHolds !== 0) ok = false;

  return ok
    ? passed(checkId, observed, evidence, ctx, SUMMARY_TARGET)
    : failed(checkId, observed, evidence, ctx, SUMMARY_TARGET);
}

interface BackupReadOutcome {
  overview: Record<string, unknown> | null;
  catalog: Record<string, unknown> | null;
  blocked: VerificationResult | null;
}

async function readOverviewAndCatalog(
  checkId: string,
  ctx: VerifierContext,
  observed: string[],
  evidence: EvidenceRow[],
  defaultTarget: string,
): Promise<BackupReadOutcome> {
  const overview = await ctx.clients.verifier.adminGet("/system/backups/overview");
  evidence.push(
    evidenceRow(
      `GET ${OVERVIEW_TARGET}`,
      OVERVIEW_TARGET,
      overview,
      overview.ok ? `${shortHttpSummary(overview)}; backup overview read` : shortHttpSummary(overview),
    ),
  );
  let blocked = blockedForResponse(overview, checkId, OVERVIEW_TARGET, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return { overview: null, catalog: null, blocked };
  const overviewBody =
    overview.ok && overview.status === 200 && isRecord(overview.body) ? overview.body : null;
  if (overviewBody === null) {
    observed.push(`backup overview ${shortHttpSummary(overview)}`);
    return { overview: null, catalog: null, blocked: null };
  }

  const catalog = await ctx.clients.verifier.adminGet("/system/backups/catalog?page=1&pageSize=20");
  evidence.push(
    evidenceRow(
      `GET ${CATALOG_TARGET}`,
      CATALOG_TARGET,
      catalog,
      catalog.ok ? `${shortHttpSummary(catalog)}; backup catalog read` : shortHttpSummary(catalog),
    ),
  );
  blocked = blockedForResponse(catalog, checkId, CATALOG_TARGET, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return { overview: overviewBody, catalog: null, blocked };
  const catalogBody =
    catalog.ok &&
    catalog.status === 200 &&
    isRecord(catalog.body) &&
    Array.isArray(catalog.body.runs) &&
    Array.isArray(catalog.body.drills)
      ? catalog.body
      : null;
  if (catalogBody === null) observed.push(`backup catalog ${shortHttpSummary(catalog)}`);
  return { overview: overviewBody, catalog: catalogBody, blocked: null };
}

export async function verifyA13BackupOverview(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "a13-backup-overview";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const read = await readOverviewAndCatalog(checkId, ctx, observed, evidence, OVERVIEW_TARGET);
  if (read.blocked) return read.blocked;
  if (read.overview === null) return failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
  const body = read.overview;
  const overviewRows = rowsFrom(body.backups);
  const catalogRows = read.catalog ? rowsFrom(read.catalog.runs) : [];
  const full = newestRow([...overviewRows, ...catalogRows], (row) => row.kind === "full");
  const drill = drillFromOverviewAndCatalog(body, read.catalog);
  const targets = rowsFrom(body.targets);
  const targetsHealthy = targets.length > 0 && targets.every((target) => target.healthy === true);
  const wal = isRecord(body.wal) ? body.wal : null;
  const walPresent = wal !== null;
  const archiveLagSeconds = wal ? numberValue(wal.archiveLagSeconds) : null;
  const lagBytes = wal ? numberValue(wal.lagBytes) : null;
  const walArchiveHealthy = body.walArchiveHealthy === true;
  const engineMode = nonEmptyString(body.engineMode);
  observed.push(
    `configured=${String(body.configured === true)}`,
    `daemonReachable=${String(body.daemonReachable === true)}`,
    `healthy=${String(body.healthy === true)}`,
    `engineMode=${engineMode ?? "missing"}`,
    `targets=${targets.map((target) => String(target.id ?? target.name ?? "unknown")).join(",") || "missing"}`,
    `targetsHealthy=${String(targetsHealthy)}`,
    walPresent ? `wal.archiveLagSeconds=${String(archiveLagSeconds ?? "missing")}` : "wal missing",
    walPresent ? `wal.lagBytes=${String(lagBytes ?? "missing")}` : "wal lagBytes missing",
    `walArchiveHealthy=${String(walArchiveHealthy)}`,
    `newest full ${full ? String(full.status ?? "missing") : "missing"}`,
    `newest drill ${drill ? String(drill.status ?? "missing") : "missing"}`,
  );
  if (read.catalog === null) observed.push("backup catalog contract missing");
  const ok =
    body.configured === true &&
    body.daemonReachable === true &&
    body.healthy === true &&
    engineMode === "pg-native" &&
    targetsHealthy &&
    walPresent &&
    archiveLagSeconds === 0 &&
    lagBytes === 0 &&
    walArchiveHealthy &&
    full !== null &&
    full.status === "PASSED" &&
    drill !== null &&
    drill.status === "PASSED" &&
    read.catalog !== null;
  return ok
    ? passed(checkId, observed, evidence, ctx, OVERVIEW_TARGET)
    : failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
}

export async function verifyA13DeltaStatus(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "a13-delta-status";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const read = await readOverviewAndCatalog(checkId, ctx, observed, evidence, OVERVIEW_TARGET);
  if (read.blocked) return read.blocked;
  if (read.overview === null) return failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
  const body = read.overview;
  const rows = [...rowsFrom(body.backups), ...(read.catalog ? rowsFrom(read.catalog.runs) : [])];
  const delta = newestRow(rows, (row) => row.kind === "delta");
  const full = newestRow(rows, (row) => row.kind === "full");
  const drill = drillFromOverviewAndCatalog(body, read.catalog);
  const deltaStatus = delta ? nonEmptyString(delta.status) : null;
  const deltaError = delta && typeof delta.errorMessage === "string" ? delta.errorMessage : null;
  const deltaOk =
    deltaStatus === "PASSED" ||
    (deltaStatus === "FAILED" &&
      deltaError !== null &&
      deltaError.includes("delta backup needs summarize_wal = on") &&
      deltaError.includes("off"));
  const ok =
    deltaOk &&
    full !== null &&
    full.status === "PASSED" &&
    drill !== null &&
    drill.status === "PASSED" &&
    read.catalog !== null;
  observed.push(
    `newest delta status=${deltaStatus ?? "missing"}`,
    `newest delta error=${deltaError ?? "none"}`,
    `newest full status=${full ? String(full.status ?? "missing") : "missing"}`,
    `newest drill status=${drill ? String(drill.status ?? "missing") : "missing"}`,
  );
  return ok
    ? passed(checkId, observed, evidence, ctx, OVERVIEW_TARGET)
    : failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
}

export async function verifyA13RestoreDrill(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "a13-restore-drill";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const overview = await ctx.clients.verifier.adminGet("/system/backups/overview");
  evidence.push(
    evidenceRow(
      `GET ${OVERVIEW_TARGET}`,
      OVERVIEW_TARGET,
      overview,
      overview.ok ? `${shortHttpSummary(overview)}; backup overview read` : shortHttpSummary(overview),
    ),
  );
  let blocked = blockedForResponse(overview, checkId, OVERVIEW_TARGET, "admin edge", observed, evidence, ctx, OVERVIEW_TARGET);
  if (blocked) return blocked;
  if (!overview.ok || overview.status !== 200 || !isRecord(overview.body)) {
    observed.push(`backup overview ${shortHttpSummary(overview)}`);
    return failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
  }
  let drill: Record<string, unknown> | null = isRecord(overview.body.latestDrill)
    ? overview.body.latestDrill
    : null;
  if (drill === null) {
    const catalog = await ctx.clients.verifier.adminGet("/system/backups/catalog?page=1&pageSize=20");
    evidence.push(
      evidenceRow(
        `GET ${CATALOG_TARGET}`,
        CATALOG_TARGET,
        catalog,
        catalog.ok ? `${shortHttpSummary(catalog)}; backup catalog read` : shortHttpSummary(catalog),
      ),
    );
    blocked = blockedForResponse(catalog, checkId, CATALOG_TARGET, "admin edge", observed, evidence, ctx, OVERVIEW_TARGET);
    if (blocked) return blocked;
    if (catalog.ok && catalog.status === 200 && isRecord(catalog.body)) {
      const drills = rowsFrom(catalog.body.drills);
      if (drills.length > 0) drill = drills[0] ?? null;
    }
  }
  if (drill === null) {
    observed.push("newest restore drill missing");
    return failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
  }
  const status = nonEmptyString(drill.status);
  const balanceMismatches = numberValue(drill.balanceMismatches);
  const auditBrokenLinks = numberValue(drill.auditBrokenLinks);
  const drift = drill.doubleEntryDrift;
  const checks = isRecord(drill.checks) ? drill.checks : null;
  const doubleEntry = checks && isRecord(checks.doubleEntry) ? checks.doubleEntry : null;
  const balanceParity = checks && isRecord(checks.balanceParity) ? checks.balanceParity : null;
  const auditChain = checks && isRecord(checks.auditChain) ? checks.auditChain : null;
  const objectStorage = checks && isRecord(checks.objectStorage) ? checks.objectStorage : null;
  observed.push(
    `drill status=${status ?? "missing"}`,
    `balanceMismatches=${String(balanceMismatches)}`,
    `auditBrokenLinks=${String(auditBrokenLinks)}`,
    `doubleEntryDrift=${String(drift)}`,
    `checks.doubleEntry.ok=${String(doubleEntry ? doubleEntry.ok === true : false)}`,
    `checks.balanceParity.ok=${String(balanceParity ? balanceParity.ok === true : false)}`,
    `checks.auditChain.ok=${String(auditChain ? auditChain.ok === true : false)}`,
  );
  if (objectStorage) {
    observed.push(
      `checks.objectStorage.ok=${String(objectStorage.ok === true)}`,
      `checks.objectStorage present=${String(nonEmptyString(objectStorage.detail) !== null)}`,
    );
  }
  const ok =
    status === "PASSED" &&
    balanceMismatches === 0 &&
    auditBrokenLinks === 0 &&
    isZeroDecimal(drift) &&
    doubleEntry !== null &&
    doubleEntry.ok === true &&
    balanceParity !== null &&
    balanceParity.ok === true &&
    auditChain !== null &&
    auditChain.ok === true;
  return ok
    ? passed(checkId, observed, evidence, ctx, OVERVIEW_TARGET)
    : failed(checkId, observed, evidence, ctx, OVERVIEW_TARGET);
}

export async function verifyA13Limits(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "a13-limits";
  const target = OVERVIEW_TARGET;
  const observed = [
    "Single host targets: local-repo, postgres-primary, wal-stream-postgres_core.",
    "Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt.",
    "Two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are not available on this single test host.",
  ];
  const evidence = [
    staticEvidence(
      "Static single-host limit",
      target,
      "This check never calls a product endpoint; it records the single-host verification limits.",
    ),
  ];
  return makeResult(checkId, "NOT_VERIFIED", observed, evidence, ctx.now, target);
}
