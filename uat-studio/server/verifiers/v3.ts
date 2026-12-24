// UAT Studio v3.2 Check Now verifiers for authored chapters (read-only product API checks).
// Every handler is GET-only through the read-only ProductClient and reports observed values.
import type { VerificationResult } from "./types.ts";
import {
  asArray,
  blockedForResponse,
  blockedPlaneMismatch,
  evidenceRow,
  failed,
  isRecord,
  moneyEquals,
  nonEmptyString,
  normalizeMoney,
  numberValue,
  passed,
  shortHttpSummary,
  staticEvidence,
  type EvidenceRow,
  type VerifierContext,
} from "./support.ts";
import { labMerchantId, portalBase } from "../credentials.ts";

const EXPECTED_PAYMENT_LINES: Array<{ account: string; direction: string; amount: string }> = [
  { account: "GATEWAY_CLEARING", direction: "DEBIT", amount: "25.0000" },
  { account: "GATEWAY_FEE_EXPENSE", direction: "DEBIT", amount: "0.3000" },
  { account: "MERCHANT_WALLET", direction: "CREDIT", amount: "24.2500" },
  { account: "PLATFORM_INCOME", direction: "CREDIT", amount: "0.7500" },
  { account: "GATEWAY_FEE_ACCRUAL", direction: "CREDIT", amount: "0.3000" },
];
const EXPECTED_MEMO = "Platform-held confirmation with gateway fee accrual";

function evaluateHealthJson(
  response: { ok: boolean; status: number; body: unknown },
  expectedService: string,
  options: { requireFakeRailsFields?: boolean } = {},
): { ok: boolean; detail: string } {
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    return { ok: false, detail: `HTTP ${response.status}` };
  }
  const body = response.body;
  const status = nonEmptyString(body.status);
  const service = nonEmptyString(body.service);
  if (status !== "ok" || service !== expectedService) {
    return {
      ok: false,
      detail: `status=${status ?? "missing"} service=${service ?? "missing"}`,
    };
  }
  if (options.requireFakeRailsFields) {
    const plane = nonEmptyString(body.executionPlane);
    const ready = body.ready === true;
    if (plane !== "SANDBOX" || !ready) {
      return { ok: false, detail: `plane=${plane ?? "missing"} ready=${String(body.ready)}` };
    }
    return { ok: true, detail: `status=ok service=${service} executionPlane=SANDBOX ready=true` };
  }
  return { ok: true, detail: `status=ok service=${service}` };
}

export async function verifyV3StackHealth(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "v3-stack-health";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const defaultTarget = "/health";
  let ok = true;

  const edgeProbes: Array<{ plane: "admin" | "merchant" | "checkout"; service: string; label: string }> = [
    { plane: "admin", service: "admin-back", label: "Admin edge" },
    { plane: "merchant", service: "merchant-back", label: "Merchant edge" },
    { plane: "checkout", service: "checkout-back", label: "Checkout edge" },
  ];
  for (const probe of edgeProbes) {
    const response = await ctx.clients.verifier.healthGet(probe.plane);
    const result = evaluateHealthJson(response, probe.service);
    if (!result.ok) ok = false;
    observed.push(`${probe.label} /health: ${result.detail}`);
    evidence.push(
      evidenceRow(`GET ${probe.label} /health`, "/health", response, `${probe.label} ${result.detail}`),
    );
  }

  const fakeRailsUrl = `${portalBase("fakeRails")}/health`;
  const fakeRails = await ctx.clients.verifier.publicGet(fakeRailsUrl, {
    allowLoopbackSelfSigned: true,
  });
  const fakeResult = evaluateHealthJson(fakeRails, "fake-rails-back", {
    requireFakeRailsFields: true,
  });
  if (!fakeResult.ok) ok = false;
  observed.push(`Fake Rails /health: ${fakeResult.detail}`);
  evidence.push(
    evidenceRow("GET Fake Rails /health", "/health", fakeRails, `Fake Rails ${fakeResult.detail}`),
  );

  const overviewTarget = "/api/v1/admin/sandbox/overview";
  const overview = await ctx.clients.verifier.adminGet("/sandbox/overview");
  evidence.push(
    evidenceRow(
      `GET ${overviewTarget}`,
      overviewTarget,
      overview,
      overview.ok ? `${shortHttpSummary(overview)}; sandbox overview read` : shortHttpSummary(overview),
    ),
  );
  const blockedOverview = blockedForResponse(
    overview,
    checkId,
    overviewTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    overviewTarget,
  );
  if (blockedOverview) return blockedOverview;
  if (!overview.ok || overview.status !== 200 || !isRecord(overview.body)) {
    ok = false;
    observed.push(`Sandbox overview: ${shortHttpSummary(overview)}`);
  } else {
    const plane = nonEmptyString(overview.body.plane);
    const reference = isRecord(overview.body.reference) ? overview.body.reference : null;
    const referenceReady = reference?.ready === true;
    const fakeRailsOk = isRecord(overview.body.fakeRails) && overview.body.fakeRails.ok === true;
    observed.push(
      `Sandbox overview plane=${plane ?? "missing"} reference.ready=${String(reference?.ready)} fakeRails.ok=${String(fakeRailsOk)}`,
    );
    if (plane !== "SANDBOX" || !referenceReady || !fakeRailsOk) ok = false;
  }

  const storageTarget = "/api/v1/admin/object-storage/summary";
  const storage = await ctx.clients.verifier.adminGet("/object-storage/summary");
  evidence.push(
    evidenceRow(
      `GET ${storageTarget}`,
      storageTarget,
      storage,
      storage.ok ? `${shortHttpSummary(storage)}; object-storage summary read` : shortHttpSummary(storage),
    ),
  );
  const blockedStorage = blockedForResponse(
    storage,
    checkId,
    storageTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    storageTarget,
  );
  if (blockedStorage) return blockedStorage;
  if (!storage.ok || storage.status !== 200 || !isRecord(storage.body)) {
    ok = false;
    observed.push(`Object storage summary: ${shortHttpSummary(storage)}`);
  } else {
    const health = isRecord(storage.body.health) ? storage.body.health : null;
    const healthOk = health?.ok === true;
    const mode = health ? nonEmptyString(health.mode) : null;
    observed.push(`Object storage health.ok=${String(healthOk)} mode=${mode ?? "missing"}`);
    if (!healthOk) ok = false;
  }

  const backupTarget = "/api/v1/admin/system/backups/overview";
  const backups = await ctx.clients.verifier.adminGet("/system/backups/overview");
  evidence.push(
    evidenceRow(
      `GET ${backupTarget}`,
      backupTarget,
      backups,
      backups.ok ? `${shortHttpSummary(backups)}; backup overview read` : shortHttpSummary(backups),
    ),
  );
  const blockedBackups = blockedForResponse(
    backups,
    checkId,
    backupTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    backupTarget,
  );
  if (blockedBackups) return blockedBackups;
  if (!backups.ok || backups.status !== 200 || !isRecord(backups.body)) {
    ok = false;
    observed.push(`Backup overview: ${shortHttpSummary(backups)}`);
  } else {
    const body = backups.body;
    const flags = {
      configured: body.configured === true,
      daemonReachable: body.daemonReachable === true,
      healthy: body.healthy === true,
      walArchiveHealthy: body.walArchiveHealthy === true,
    };
    observed.push(
      `Backup overview configured=${String(flags.configured)} daemonReachable=${String(flags.daemonReachable)} healthy=${String(flags.healthy)} walArchiveHealthy=${String(flags.walArchiveHealthy)}`,
    );
    if (!flags.configured || !flags.daemonReachable || !flags.healthy || !flags.walArchiveHealthy) {
      ok = false;
    }
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyV3AdminSession(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "v3-admin-session";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const target = "/api/v1/admin/auth/me";
  const response = await ctx.clients.verifier.adminGet("/auth/me");
  evidence.push(
    evidenceRow(
      `GET ${target}`,
      target,
      response,
      response.ok ? `${shortHttpSummary(response)}; authenticated principal read` : shortHttpSummary(response),
    ),
  );
  const blocked = blockedForResponse(response, checkId, target, "admin edge", observed, evidence, ctx, target);
  if (blocked) return blocked;
  if (!response.ok || response.status !== 200 || !isRecord(response.body)) {
    observed.push(`Admin session ${shortHttpSummary(response)}`);
    return failed(checkId, observed, evidence, ctx, target);
  }
  const principal = isRecord(response.body.principal) ? response.body.principal : null;
  const role = principal ? nonEmptyString(principal.role) : null;
  const kind = principal ? nonEmptyString(principal.kind) : null;
  const platformName = nonEmptyString(response.body.platformName);
  observed.push(
    `principal present=${String(principal !== null)}`,
    `principal.role=${role ?? "missing"}`,
    `principal.kind=${kind ?? "missing"}`,
    `platformName=${platformName ?? "missing"}`,
  );
  const ok = principal !== null && role !== null && platformName !== null;
  return ok
    ? passed(checkId, observed, evidence, ctx, target)
    : failed(checkId, observed, evidence, ctx, target);
}

const DEV_MERCHANT_EMAIL_FALLBACK = "dev-merchant@payment-gateway.local";

function devMerchantEmail(): string {
  const raw = process.env.DEV_MERCHANT_EMAIL;
  return typeof raw === "string" && raw.trim().length > 0 ? raw.trim() : DEV_MERCHANT_EMAIL_FALLBACK;
}

interface SandboxMerchantListRow {
  id: string;
  name: string;
}

export async function verifyV3SandboxDemoWorkspace(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "v3-sandbox-demo-workspace";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const overviewTarget = "/api/v1/admin/sandbox/overview";
  const defaultTarget = "/api/v1/admin/sandbox/merchants";
  let ok = true;

  const overview = await ctx.clients.verifier.adminGet("/sandbox/overview");
  evidence.push(
    evidenceRow(
      `GET ${overviewTarget}`,
      overviewTarget,
      overview,
      overview.ok ? `${shortHttpSummary(overview)}; sandbox overview read` : shortHttpSummary(overview),
    ),
  );
  const blockedOverview = blockedForResponse(
    overview,
    checkId,
    overviewTarget,
    "admin edge",
    observed,
    evidence,
    ctx,
    defaultTarget,
  );
  if (blockedOverview) return blockedOverview;
  if (!overview.ok || overview.status !== 200 || !isRecord(overview.body)) {
    ok = false;
    observed.push(`Sandbox overview ${shortHttpSummary(overview)}`);
  } else {
    const plane = nonEmptyString(overview.body.plane);
    const reference = isRecord(overview.body.reference) ? overview.body.reference : null;
    const referenceReady = reference?.ready === true;
    const fakeRailsOk = isRecord(overview.body.fakeRails) && overview.body.fakeRails.ok === true;
    observed.push(
      `Sandbox overview plane=${plane ?? "missing"} reference.ready=${String(reference?.ready)} fakeRails.ok=${String(fakeRailsOk)}`,
    );
    if (plane !== "SANDBOX") return blockedPlaneMismatch(checkId, observed, evidence, ctx, defaultTarget);
    if (!referenceReady || !fakeRailsOk) ok = false;
  }

  // List the Sandbox portfolio (names are searchable there; ids and names are reported below).
  const listPath = "/sandbox/merchants?page=1&pageSize=200";
  const listTarget = `/api/v1/admin${listPath}`;
  const list = await ctx.clients.verifier.adminGet(listPath);
  evidence.push(
    evidenceRow(
      `GET ${listTarget}`,
      listTarget,
      list,
      list.ok ? `${shortHttpSummary(list)}; Sandbox merchants list read` : shortHttpSummary(list),
    ),
  );
  const blockedList = blockedForResponse(list, checkId, listTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blockedList) return blockedList;
  const merchants: SandboxMerchantListRow[] = [];
  if (list.ok && list.status === 200 && isRecord(list.body)) {
    for (const row of asArray(list.body.merchants).filter(isRecord)) {
      const id = nonEmptyString(row.id);
      if (id === null) continue;
      const name =
        nonEmptyString(row.tradeName) ??
        nonEmptyString(row.legalName) ??
        nonEmptyString(row.displayName) ??
        `Sandbox Merchant ${id.slice(0, 8)}`;
      merchants.push({ id, name });
    }
    observed.push(`Sandbox merchants listed=${merchants.length}`);
  } else {
    observed.push(`Sandbox merchants list ${shortHttpSummary(list)}`);
  }
  const nameById = new Map(merchants.map((row) => [row.id, row.name]));

  // Resolve the practice merchant's Live user -> mirrored Sandbox merchant id.
  const email = devMerchantEmail();
  const usersPath = `/users?search=${encodeURIComponent(email)}&page=1&pageSize=5`;
  const usersTarget = `/api/v1/admin${usersPath}`;
  const users = await ctx.clients.verifier.adminGet(usersPath);
  evidence.push(
    evidenceRow(
      `GET ${usersTarget}`,
      usersTarget,
      users,
      users.ok ? `${shortHttpSummary(users)}; dev-merchant account lookup read` : shortHttpSummary(users),
    ),
  );
  let devMerchantId: string | null = null;
  if (users.ok && users.status === 200 && isRecord(users.body)) {
    const rows = asArray(users.body.users).filter(isRecord);
    const devUser =
      rows.find((row) => typeof row.email === "string" && row.email.toLowerCase() === email.toLowerCase()) ?? null;
    devMerchantId = devUser ? nonEmptyString(devUser.merchantId) : null;
    observed.push(
      `dev-merchant account ${devUser ? "found" : "missing"}${devMerchantId ? ` merchantId=${devMerchantId}` : ""}`,
    );
  } else {
    observed.push(`dev-merchant account lookup ${shortHttpSummary(users)}`);
  }

  interface Candidate {
    id: string;
    source: string;
    name: string;
  }
  const candidates: Candidate[] = [];
  const addCandidate = (id: string, source: string): void => {
    if (candidates.some((candidate) => candidate.id === id)) return;
    candidates.push({
      id,
      source,
      name: nameById.get(id) ?? `Sandbox Merchant ${id.slice(0, 8)}`,
    });
  };
  const requested = nonEmptyString(params.merchantId);
  if (requested !== null) {
    addCandidate(requested, "requested merchantId");
  } else {
    if (devMerchantId !== null && merchants.some((row) => row.id === devMerchantId)) {
      addCandidate(devMerchantId, "dev-merchant Sandbox merchant");
    }
    const namedDev = merchants.find((row) => row.name.toLowerCase() === "development test merchant");
    if (namedDev) addCandidate(namedDev.id, "Development Test Merchant row");
    addCandidate(labMerchantId(), "lab merchant");
  }

  let verified: (Candidate & {
    wallets: number;
    applications: number;
    links: number;
  }) | null = null;

  for (const candidate of candidates) {
    const merchantPath = `/sandbox/merchants/${encodeURIComponent(candidate.id)}/overview`;
    const merchantTarget = `/api/v1/admin${merchantPath}`;
    const merchant = await ctx.clients.verifier.adminGet(merchantPath);
    evidence.push(
      evidenceRow(
        `GET ${merchantTarget}`,
        merchantTarget,
        merchant,
        merchant.ok ? `${shortHttpSummary(merchant)}; merchant sandbox overview read` : shortHttpSummary(merchant),
      ),
    );
    const blockedMerchant = blockedForResponse(
      merchant,
      checkId,
      merchantTarget,
      "admin edge",
      observed,
      evidence,
      ctx,
      defaultTarget,
    );
    if (blockedMerchant) return blockedMerchant;
    if (!merchant.ok || merchant.status !== 200 || !isRecord(merchant.body)) {
      observed.push(
        `merchant ${candidate.id} (${candidate.name}) [${candidate.source}]: overview ${shortHttpSummary(merchant)}`,
      );
      continue;
    }
    const counts = isRecord(merchant.body.counts) ? merchant.body.counts : null;
    const wallets = counts ? numberValue(counts.wallets) : null;
    const applications = counts ? numberValue(counts.applications) : null;
    const links = counts ? numberValue(counts.links) : null;
    const walletRows = asArray(merchant.body.wallets).filter(isRecord);
    const lydWallet = walletRows.some((wallet) => wallet.currency === "LYD");
    const satisfied =
      wallets !== null &&
      applications !== null &&
      links !== null &&
      wallets >= 1 &&
      applications >= 1 &&
      links >= 3 &&
      lydWallet;
    const line = `merchant ${candidate.id} name=${candidate.name} source=${candidate.source}: wallets=${String(wallets)} applications=${String(applications)} links=${String(links)} lydWallet=${String(lydWallet)}`;
    observed.push(satisfied ? `verified ${line}` : line);
    if (satisfied) {
      verified = {
        ...candidate,
        wallets,
        applications,
        links,
      };
      evidence.push(
        staticEvidence(
          "Verified Sandbox merchant",
          merchantTarget,
          `verified merchant name=${candidate.name} id=${candidate.id} source=${candidate.source} wallets=${wallets} applications=${applications} links=${links} lydWallet=true`,
        ),
      );
      break;
    }
  }

  if (verified === null) {
    ok = false;
    observed.push(
      "No Sandbox demo workspace found for the dev-merchant Sandbox merchant, the lab merchant, or the requested merchantId.",
    );
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyV3DevMerchantScope(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "v3-dev-merchant-scope";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const email = devMerchantEmail();
  const usersPath = `/users?search=${encodeURIComponent(email)}&page=1&pageSize=5`;
  const usersTarget = `/api/v1/admin${usersPath}`;
  const defaultTarget = usersTarget;
  const users = await ctx.clients.verifier.adminGet(usersPath);
  evidence.push(
    evidenceRow(
      `GET ${usersTarget}`,
      usersTarget,
      users,
      users.ok ? `${shortHttpSummary(users)}; dev-merchant account lookup read` : shortHttpSummary(users),
    ),
  );
  const blockedUsers = blockedForResponse(users, checkId, usersTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blockedUsers) return blockedUsers;
  if (!users.ok || users.status !== 200 || !isRecord(users.body)) {
    observed.push(`dev-merchant account lookup ${shortHttpSummary(users)}`);
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }
  const rows = asArray(users.body.users).filter(isRecord);
  const row =
    rows.find((entry) => typeof entry.email === "string" && entry.email.toLowerCase() === email.toLowerCase()) ?? null;
  if (row === null) {
    observed.push(`dev-merchant account ${email} not found`);
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }
  const userId = nonEmptyString(row.id);
  if (userId === null) {
    observed.push(`dev-merchant account ${email} has no user id`);
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }
  const detailPath = `/users/${encodeURIComponent(userId)}`;
  const detailTarget = `/api/v1/admin${detailPath}`;
  const detail = await ctx.clients.verifier.adminGet(detailPath);
  evidence.push(
    evidenceRow(
      `GET ${detailTarget}`,
      detailTarget,
      detail,
      detail.ok ? `${shortHttpSummary(detail)}; dev-merchant user detail read` : shortHttpSummary(detail),
    ),
  );
  const blockedDetail = blockedForResponse(detail, checkId, detailTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blockedDetail) return blockedDetail;
  if (!detail.ok || detail.status !== 200 || !isRecord(detail.body)) {
    observed.push(`dev-merchant user detail ${shortHttpSummary(detail)}`);
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }
  const user = isRecord(detail.body.user) ? detail.body.user : null;
  const rawScopes = user ? user.appScopeIds : undefined;
  const scopes = Array.isArray(rawScopes) ? rawScopes : [];
  const unscoped = user !== null && Array.isArray(rawScopes) && scopes.length === 0;
  const merchantId = nonEmptyString(row.merchantId) ?? (user ? nonEmptyString(user.merchantId) : null);
  observed.push(
    `dev-merchant email=${email}`,
    `userId=${userId}`,
    `merchantId=${merchantId ?? "missing"}`,
    `appScopeIds=${JSON.stringify(scopes)}`,
    `scoped=${String(!unscoped)}`,
    unscoped
      ? "DEV_MERCHANT_UNSCOPED is applied: Create link can use the Sandbox application."
      : "DEV_MERCHANT_UNSCOPED is NOT applied: Create link in Sandbox Checkout Links will return 403 APP_SCOPE_VIOLATION for the Sandbox application.",
  );
  evidence.push(
    staticEvidence(
      "dev-merchant app scopes",
      usersTarget,
      unscoped
        ? `appScopeIds=[] (unscoped) for ${email}`
        : `appScopeIds=${JSON.stringify(scopes)} (scoped) for ${email}`,
    ),
  );
  return unscoped
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

interface PaymentCheckOptions {
  checkId: string;
  fourWay: boolean;
}

async function verifyPaymentByReference(
  params: Record<string, string>,
  ctx: VerifierContext,
  options: PaymentCheckOptions,
): Promise<VerificationResult> {
  const { checkId, fourWay } = options;
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const reference = nonEmptyString(params.reference);
  const defaultTarget = "/api/v1/admin/sandbox/mirror/transactions";
  if (reference === null) {
    const line = "Missing required parameter: reference (PA-…).";
    observed.push(line);
    evidence.push(staticEvidence("Payment reference", defaultTarget, line));
    return failed(checkId, observed, evidence, ctx, defaultTarget);
  }
  let ok = true;

  const searchPath = `/sandbox/mirror/transactions?search=${encodeURIComponent(reference)}&page=1&pageSize=20`;
  const searchTarget = `/api/v1/admin${searchPath}`;
  const search = await ctx.clients.verifier.adminGet(searchPath);
  evidence.push(
    evidenceRow(
      `GET ${searchTarget}`,
      searchTarget,
      search,
      search.ok ? `${shortHttpSummary(search)}; Sandbox attempt search read` : shortHttpSummary(search),
    ),
  );
  let blocked = blockedForResponse(search, checkId, searchTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  let attemptId: string | null = null;
  let linkId: string | null = null;
  if (!search.ok || search.status !== 200 || !isRecord(search.body)) {
    ok = false;
    observed.push(`Sandbox attempt search ${shortHttpSummary(search)}`);
  } else {
    const rows = asArray(search.body.transactions).filter(isRecord);
    const matching = rows.filter((row) => row.reference === reference);
    observed.push(`Sandbox attempt rows for reference=${matching.length}`);
    if (matching.length !== 1) {
      ok = false;
    } else {
      const row = matching[0];
      attemptId = nonEmptyString(row.id);
      linkId = nonEmptyString(row.linkId);
      observed.push(
        `attempt status=${String(row.status)} amount=${normalizeMoney(row.requestedAmount) ?? "missing"} ${String(row.currency ?? "")}`.trim(),
      );
      if (
        attemptId === null ||
        row.status !== "SUCCEEDED" ||
        normalizeMoney(row.requestedAmount) !== "25.0000" ||
        row.currency !== "LYD" ||
        nonEmptyString(row.ledgerEntryId) === null
      ) {
        ok = false;
      }
    }
  }

  if (attemptId !== null) {
    const detailPath = `/sandbox/mirror/attempts/${encodeURIComponent(attemptId)}`;
    const detailTarget = `/api/v1/admin${detailPath}`;
    const detail = await ctx.clients.verifier.adminGet(detailPath);
    evidence.push(
      evidenceRow(
        `GET ${detailTarget}`,
        detailTarget,
        detail,
        detail.ok ? `${shortHttpSummary(detail)}; attempt detail read` : shortHttpSummary(detail),
      ),
    );
    blocked = blockedForResponse(detail, checkId, detailTarget, "admin edge", observed, evidence, ctx, defaultTarget);
    if (blocked) return blocked;
    if (!detail.ok || detail.status !== 200 || !isRecord(detail.body)) {
      ok = false;
      observed.push(`attempt detail ${shortHttpSummary(detail)}`);
    } else {
      const attempt = isRecord(detail.body.attempt) ? detail.body.attempt : null;
      const group = isRecord(detail.body.attemptGroup) ? detail.body.attemptGroup : null;
      const successCount = group ? numberValue(group.successCount) : null;
      const status = attempt ? nonEmptyString(attempt.status) : null;
      const ledgerId = attempt ? nonEmptyString(attempt.ledgerEntryId) : null;
      const requested = attempt ? normalizeMoney(attempt.requestedAmount) : null;
      const currency = attempt ? nonEmptyString(attempt.currency) : null;
      const attemptLinkId = attempt ? nonEmptyString(attempt.linkId) : null;
      if (attemptLinkId !== null) linkId = attemptLinkId;
      observed.push(
        `attempt detail status=${status ?? "missing"} ledgerEntryId=${ledgerId ? "present" : "missing"} requestedAmount=${requested ?? "missing"} currency=${currency ?? "missing"}`,
      );
      if (
        attempt === null ||
        status !== "SUCCEEDED" ||
        ledgerId === null ||
        requested !== "25.0000" ||
        currency !== "LYD"
      ) {
        ok = false;
      }
      if (fourWay) {
        observed.push(`attemptGroup.successCount=${String(successCount)}`);
        if (successCount !== 1) ok = false;
      }
    }

    if (fourWay) {
      if (linkId === null) {
        ok = false;
        observed.push("attempt.linkId missing; link attempt rows not checked");
      } else {
        const linkPath = `/sandbox/mirror/transactions?linkId=${encodeURIComponent(linkId)}&page=1&pageSize=20`;
        const linkTarget = `/api/v1/admin${linkPath}`;
        const linkList = await ctx.clients.verifier.adminGet(linkPath);
        evidence.push(
          evidenceRow(
            `GET ${linkTarget}`,
            linkTarget,
            linkList,
            linkList.ok ? `${shortHttpSummary(linkList)}; link attempt rows read` : shortHttpSummary(linkList),
          ),
        );
        blocked = blockedForResponse(linkList, checkId, linkTarget, "admin edge", observed, evidence, ctx, defaultTarget);
        if (blocked) return blocked;
        if (!linkList.ok || linkList.status !== 200 || !isRecord(linkList.body)) {
          ok = false;
          observed.push(`link attempt rows ${shortHttpSummary(linkList)}`);
        } else {
          const rows = asArray(linkList.body.transactions).filter(isRecord);
          const total = numberValue(linkList.body.total);
          const oneRow = rows.length === 1 && rows[0]?.id === attemptId && (total === null || total === 1);
          observed.push(`link attempt rows=${rows.length} total=${String(total)} oneAttempt=${String(oneRow)}`);
          if (!oneRow) ok = false;
        }
      }
    }

    const listPath = `/sandbox/mirror/finance/journal-entries?search=${encodeURIComponent(attemptId)}&page=1&pageSize=20`;
    const listTarget = `/api/v1/admin${listPath}`;
    const journalList = await ctx.clients.verifier.adminGet(listPath);
    evidence.push(
      evidenceRow(
        `GET ${listTarget}`,
        listTarget,
        journalList,
        journalList.ok ? `${shortHttpSummary(journalList)}; journal list read` : shortHttpSummary(journalList),
      ),
    );
    blocked = blockedForResponse(journalList, checkId, listTarget, "admin edge", observed, evidence, ctx, defaultTarget);
    if (blocked) return blocked;
    let entryId: string | null = null;
    if (!journalList.ok || journalList.status !== 200 || !isRecord(journalList.body)) {
      ok = false;
      observed.push(`journal list ${shortHttpSummary(journalList)}`);
    } else {
      const entries = asArray(journalList.body.journalEntries)
        .filter(isRecord)
        .filter((entry) => entry.refId === attemptId);
      observed.push(`journal entries for the attempt=${entries.length}`);
      if (entries.length !== 1) {
        ok = false;
      } else {
        entryId = nonEmptyString(entries[0]!.id);
        if (entryId === null) ok = false;
      }
    }

    if (entryId !== null) {
      const detailPath = `/sandbox/mirror/finance/journal-entries/${encodeURIComponent(entryId)}`;
      const detailTarget = `/api/v1/admin${detailPath}`;
      const journalDetail = await ctx.clients.verifier.adminGet(detailPath);
      evidence.push(
        evidenceRow(
          `GET ${detailTarget}`,
          detailTarget,
          journalDetail,
          journalDetail.ok ? `${shortHttpSummary(journalDetail)}; journal detail read` : shortHttpSummary(journalDetail),
        ),
      );
      blocked = blockedForResponse(journalDetail, checkId, detailTarget, "admin edge", observed, evidence, ctx, defaultTarget);
      if (blocked) return blocked;
      if (!journalDetail.ok || journalDetail.status !== 200 || !isRecord(journalDetail.body)) {
        ok = false;
        observed.push(`journal detail ${shortHttpSummary(journalDetail)}`);
      } else {
        const body = journalDetail.body;
        const rawLines = asArray(body.lines);
        const matched = EXPECTED_PAYMENT_LINES.map(() => false);
        let linesOk = body.balanced === true && rawLines.length === EXPECTED_PAYMENT_LINES.length;
        if (!moneyEquals(body.totalDebit, "25.3000") || !moneyEquals(body.totalCredit, "25.3000")) {
          linesOk = false;
        }
        for (const raw of rawLines) {
          if (!isRecord(raw)) {
            linesOk = false;
            continue;
          }
          const gl = isRecord(raw.glAccount) ? raw.glAccount : null;
          const account = gl ? nonEmptyString(gl.accountType) : null;
          const direction = nonEmptyString(raw.direction)?.toUpperCase() ?? null;
          const amount = normalizeMoney(raw.amount);
          const index = EXPECTED_PAYMENT_LINES.findIndex(
            (expected, idx) =>
              !matched[idx] &&
              expected.account === account &&
              expected.direction === direction &&
              expected.amount === amount,
          );
          if (index === -1) linesOk = false;
          else matched[index] = true;
        }
        if (matched.some((value) => !value)) linesOk = false;
        const description =
          nonEmptyString(body.description) ?? nonEmptyString(body.memo) ?? "";
        const memoOk = description.includes(EXPECTED_MEMO);
        observed.push(
          `journal balanced=${String(body.balanced)} totalDebit=${String(body.totalDebit)} totalCredit=${String(body.totalCredit)} lines=${rawLines.length} fiveLinesMatched=${String(linesOk)} memoOk=${String(memoOk)}`,
        );
        if (!linesOk || !memoOk) ok = false;
      }
    }
  }

  const txPath = `/sandbox/fake-rails/transactions?reference=${encodeURIComponent(reference)}&limit=20`;
  const txTarget = `/api/v1/admin${txPath}`;
  const txs = await ctx.clients.verifier.adminGet(txPath);
  evidence.push(
    evidenceRow(
      `GET ${txTarget}`,
      txTarget,
      txs,
      txs.ok ? `${shortHttpSummary(txs)}; Fake Rails transactions read` : shortHttpSummary(txs),
    ),
  );
  blocked = blockedForResponse(txs, checkId, txTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  if (!txs.ok || txs.status !== 200 || !isRecord(txs.body)) {
    ok = false;
    observed.push(`Fake Rails transactions ${shortHttpSummary(txs)}`);
  } else {
    const plane = nonEmptyString(txs.body.plane);
    const rows = asArray(txs.body.rows).filter(isRecord);
    const matching = rows.filter(
      (row) => typeof row.our_reference === "string" && row.our_reference.includes(reference),
    );
    if (plane !== "SANDBOX" || matching.length !== 1) {
      ok = false;
      observed.push(`Fake Rails plane=${plane ?? "missing"} rows for reference=${matching.length}`);
    } else {
      const row = matching[0]!;
      const status = nonEmptyString(row.status);
      const settledOk = moneyEquals(row.settled_amount_lyd, "25.0000");
      const held = row.held_amount_lyd;
      const heldOk =
        held === null ||
        held === undefined ||
        held === "" ||
        moneyEquals(held, "0") ||
        moneyEquals(held, "25.0000");
      observed.push(
        `Fake Rails row status=${status ?? "missing"} settled=${String(row.settled_amount_lyd)} held=${String(held)}`,
      );
      if (status !== "PAID" || !settledOk || !heldOk) ok = false;
    }
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}

export async function verifyV3PaymentSettledBalanced(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  return verifyPaymentByReference(params, ctx, {
    checkId: "v3-payment-settled-balanced",
    fourWay: false,
  });
}

export async function verifyV3FourWayMatch(
  params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  return verifyPaymentByReference(params, ctx, {
    checkId: "v3-four-way-match",
    fourWay: true,
  });
}

export async function verifyV3AdminDashboard(
  _params: Record<string, string>,
  ctx: VerifierContext,
): Promise<VerificationResult> {
  const checkId = "v3-admin-dashboard";
  const observed: string[] = [];
  const evidence: EvidenceRow[] = [];
  const statsTarget = "/api/v1/admin/stats/overview?period=7d&currency=LYD";
  const invariantTarget = "/api/v1/admin/finance/invariant-check";
  const defaultTarget = statsTarget;
  let ok = true;

  const stats = await ctx.clients.verifier.adminGet("/stats/overview?period=7d&currency=LYD");
  evidence.push(
    evidenceRow(
      `GET ${statsTarget}`,
      statsTarget,
      stats,
      stats.ok ? `${shortHttpSummary(stats)}; dashboard overview read` : shortHttpSummary(stats),
    ),
  );
  let blocked = blockedForResponse(stats, checkId, statsTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  if (!stats.ok || stats.status !== 200 || !isRecord(stats.body)) {
    ok = false;
    observed.push(`Dashboard overview ${shortHttpSummary(stats)}`);
  } else {
    const body = stats.body;
    const attemptsTotal = numberValue(body.attemptsTotal);
    const unknownBacklog = numberValue(body.unknownBacklog);
    const merchantsActive = numberValue(body.merchantsActive);
    const approvalPending = numberValue(body.approvalPending);
    const operatorOpen = numberValue(body.operatorOpen);
    const grossVolume = normalizeMoney(body.grossVolume);
    const routeHealth = isRecord(body.routeHealth) ? body.routeHealth : null;
    observed.push(
      `attemptsTotal=${String(attemptsTotal)} grossVolume=${grossVolume ?? "missing"} unknownBacklog=${String(unknownBacklog)} merchantsActive=${String(merchantsActive)} approvalPending=${String(approvalPending)} operatorOpen=${String(operatorOpen)} routeHealth=${String(routeHealth !== null)}`,
    );
    if (
      attemptsTotal === null ||
      unknownBacklog === null ||
      merchantsActive === null ||
      approvalPending === null ||
      operatorOpen === null ||
      grossVolume === null ||
      routeHealth === null ||
      numberValue(routeHealth.healthy) === null
    ) {
      ok = false;
    }
  }

  const invariant = await ctx.clients.verifier.adminGet("/finance/invariant-check");
  evidence.push(
    evidenceRow(
      `GET ${invariantTarget}`,
      invariantTarget,
      invariant,
      invariant.ok ? `${shortHttpSummary(invariant)}; ledger invariant check read` : shortHttpSummary(invariant),
    ),
  );
  blocked = blockedForResponse(invariant, checkId, invariantTarget, "admin edge", observed, evidence, ctx, defaultTarget);
  if (blocked) return blocked;
  if (!invariant.ok || invariant.status !== 200 || !isRecord(invariant.body)) {
    ok = false;
    observed.push(`Ledger invariant check ${shortHttpSummary(invariant)}`);
  } else {
    const body = invariant.body;
    const isOk = body.ok === true;
    const drift = normalizeMoney(body.drift);
    const zeroDrift = drift !== null && /^-?0+(?:\.0+)?$/.test(drift);
    const leftSide = normalizeMoney(body.leftSide);
    const rightSide = normalizeMoney(body.rightSide);
    const sidesMatch = leftSide !== null && rightSide !== null && leftSide === rightSide;
    observed.push(
      `ledger invariant ok=${String(isOk)} drift=${drift ?? "missing"} leftSide=${leftSide ?? "missing"} rightSide=${rightSide ?? "missing"}`,
    );
    if (!isOk || !zeroDrift || !sidesMatch) ok = false;
  }

  return ok
    ? passed(checkId, observed, evidence, ctx, defaultTarget)
    : failed(checkId, observed, evidence, ctx, defaultTarget);
}
