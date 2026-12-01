/**
 * Launcher and control-plane client for `fake-rails-rs`.
 *
 * The Sandbox money journeys need a deterministic rail fate. The harness uses the real control
 * plane (`/control/scenarios/*`, `/control/transactions`) rather than reimplementing OTP derivation
 * or the chaos engine: the same protocol the Sandbox core uses. OTPs are returned to the caller but
 * are never written to a report.
 *
 * The service is started on loopback with freshly generated secrets. `FAKE_RAILS_TIMEOUT_HANG_MS`
 * is lowered so the timeout journey finishes in about a second instead of the production 20 s.
 */

import { randomBytes } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { freePort } from "./edge-launcher";
import { resolveFakeRailsCommand } from "./binaries";
import { redactedTail, redactText } from "./redact";

export interface FakeRailsSecrets {
  adminUser: string;
  adminPassword: string;
  jwtSecret: string;
  seederToken: string;
  controlToken: string;
}

export interface FakeRailsTransaction {
  id: string;
  railCode: string;
  ourReference: string;
  status: string;
  expectedOtp: string | null;
  amountLyd: string | null;
  createdAt: string | null;
}

export interface FakeRailsCheckoutHelper {
  ourReference: string;
  providerReference: string | null;
  expectedOtp: string | null;
  collectionMode: string;
  boundAccountIdentifier: string | null;
  canSimulateMobilePushOrQrApproval: boolean;
  qrPayload: string | null;
  deepLinkUrl: string | null;
  redirectUrl: string | null;
}

export interface FakeRailsHandle {
  baseUrl: string;
  port: number;
  dataDir: string;
  secrets: FakeRailsSecrets;
  request: (
    pathOrUrl: string,
    init?: { method?: string; headers?: Record<string, string>; body?: string },
  ) => Promise<{ status: number; bodyText: string }>;
  setPreset: (railCode: string, preset: "healthy" | "flaky" | "timeout_on_confirm" | "outage") => Promise<void>;
  putScenario: (railCode: string, patch: unknown) => Promise<void>;
  resetScenarios: () => Promise<void>;
  findTransaction: (input: {
    reference: string;
    railCode?: string;
  }) => Promise<FakeRailsTransaction | null>;
  checkoutHelper: (reference: string) => Promise<FakeRailsCheckoutHelper | null>;
  simulateAction: (
    reference: string,
    action: "APPROVE_PUSH_OR_QR" | "DECLINE_PUSH_OR_QR" | "APPROVE_WITH_VARIANCE",
  ) => Promise<void>;
  logs: () => string[];
  stop: () => Promise<void>;
}

export const generateFakeRailsSecrets = (): FakeRailsSecrets => ({
  adminUser: "parity-tester",
  adminPassword: randomBytes(32).toString("base64url"),
  jwtSecret: randomBytes(48).toString("base64url"),
  seederToken: randomBytes(48).toString("base64url"),
  controlToken: randomBytes(48).toString("base64url"),
});

/**
 * A deterministic terminal-decline scenario for one rail. The fake rails `applyPreset` catalogue
 * has `timeout_on_confirm` but no decline preset, so the harness sets the same fields the UI sets:
 * 100% SUBMIT failure with `TERMINAL_DECLINE_INSUFFICIENT_FUNDS` selected.
 */
export const declineScenario = (): Record<string, unknown> => ({
  enabled: true,
  overallFailureChancePercent: 100,
  phaseBreakdown: {
    initiateFailWeight: 0,
    submitFailWeight: 100,
    verifyFailWeight: 0,
    webhookFailWeight: 0,
    refundFailWeight: 0,
  },
  failureModeWeights: {
    TERMINAL_DECLINE_INSUFFICIENT_FUNDS: 100,
    LIMIT_EXCEEDED_CUSTOMER_CEILING: 0,
    WRONG_OTP_RETRYABLE: 0,
    HTTP_500_GATEWAY_FAULT: 0,
    TIMEOUT_HANG_ABOVE_STEP_TTL: 0,
    SOCKET_RESET_MID_STREAM: 0,
    MALFORMED_OR_UNMAPPED_200_BODY: 0,
    RATE_LIMIT_HTTP_429: 0,
    AMOUNT_ROUNDING_MISMATCH: 0,
    CONFLICTING_WEBHOOK_VS_INQUIRY: 0,
  },
});

const asRecord = (value: unknown): Record<string, unknown> =>
  value !== null && typeof value === "object" ? (value as Record<string, unknown>) : {};

const stringOrNull = (value: unknown): string | null =>
  typeof value === "string" && value.length > 0 ? value : null;

const transactionFromRow = (value: unknown): FakeRailsTransaction | null => {
  const row = asRecord(value);
  const id = stringOrNull(row.id);
  if (!id) return null;
  return {
    id,
    railCode: String(row.rail_code ?? row.railCode ?? ""),
    ourReference: String(row.our_reference ?? row.ourReference ?? ""),
    status: String(row.status ?? ""),
    expectedOtp: stringOrNull(row.expected_otp ?? row.expectedOtp),
    amountLyd: stringOrNull(row.normalized_amount_lyd ?? row.normalizedAmountLyd),
    createdAt: stringOrNull(row.created_at ?? row.createdAt),
  };
};

const delay = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });

export interface StartFakeRailsOptions {
  secrets?: FakeRailsSecrets;
  port?: number;
  tmpDir?: string;
  healthTimeoutMs?: number;
  /**
   * Base the emulator uses for outbound webhooks: `${base}/{gateway}/{env}/{pathToken}`.
   *
   * The dual-database replay points this at its loopback webhook bridge so the webhook reaches
   * the core under test over the mTLS checkout channel. Omitted => the emulator's documented
   * default (`http://127.0.0.1:4103/api/v1/inbound`).
   */
  coreInboundBaseUrl?: string;
}

export const startFakeRails = async (
  options: StartFakeRailsOptions = {},
): Promise<FakeRailsHandle> => {
  const secrets = options.secrets ?? generateFakeRailsSecrets();
  const port = options.port ?? (await freePort());
  const root = options.tmpDir ?? process.env.PARITY_TMP_DIR ?? "/tmp/opencode";
  fs.mkdirSync(root, { recursive: true });
  const dataDir = fs.mkdtempSync(path.join(root, "pg-fake-rails-"));
  const dbPath = path.join(dataDir, "fake-rails.sqlite");
  const baseUrl = `http://127.0.0.1:${port}`;
  const logs: string[] = [];
  const log = (line: string): void => {
    const clean = redactText(line);
    if (clean.trim().length === 0) return;
    logs.push(clean);
    if (logs.length > 400) logs.splice(0, logs.length - 400);
  };

  const resolved = resolveFakeRailsCommand();
  const command = [...resolved.command, "serve"];
  log(`$ ${command.join(" ")} (cwd ${resolved.cwd})`);
  const inboundBase = options.coreInboundBaseUrl ?? process.env.CORE_INBOUND_BASE_URL;
  const webhookHost = (() => {
    if (!inboundBase) return undefined;
    try {
      const parsed = new URL(inboundBase);
      return parsed.port ? `${parsed.hostname}:${parsed.port}` : parsed.hostname;
    } catch {
      return undefined;
    }
  })();
  const proc = Bun.spawn({
    cmd: command,
    cwd: resolved.cwd,
    env: {
      ...process.env,
      PORT: String(port),
      HOST: "127.0.0.1",
      NODE_ENV: "development",
      RUST_LOG: "warn",
      FAKE_RAILS_DATA_DIR: dataDir,
      FAKE_RAILS_DB_PATH: dbPath,
      FAKE_RAILS_ENABLED: "true",
      FAKE_RAILS_ALLOW_IN_PRODUCTION: "false",
      FAKE_RAILS_ADMIN_USER: secrets.adminUser,
      FAKE_RAILS_ADMIN_PASSWORD: secrets.adminPassword,
      FAKE_RAILS_JWT_SECRET: secrets.jwtSecret,
      FAKE_RAILS_SEEDER_TOKEN: secrets.seederToken,
      FAKE_RAILS_CONTROL_TOKEN: secrets.controlToken,
      FAKE_RAILS_PUBLIC_BASE_URL: baseUrl,
      FAKE_RAILS_BROWSER_BASE_URL: baseUrl,
      FAKE_RAILS_ALLOWED_CIDRS: "127.0.0.1/32,::1/128",
      FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS: ["127.0.0.1", "localhost", webhookHost]
        .filter((value): value is string => typeof value === "string" && value.length > 0)
        .join(","),
      ...(inboundBase ? { CORE_INBOUND_BASE_URL: inboundBase } : {}),
      FAKE_RAILS_TIMEOUT_HANG_MS: "1000",
      FAKE_RAILS_TRUST_PROXY: "loopback",
    },
    stdout: "pipe",
    stderr: "pipe",
    stdin: "ignore",
    detached: process.platform !== "win32",
  });

  const pump = async (
    stream: ReadableStream<Uint8Array> | null,
    kind: "out" | "err",
  ): Promise<void> => {
    if (!stream) return;
    const decoder = new TextDecoder();
    let pending = "";
    for await (const chunk of stream) {
      pending += decoder.decode(chunk, { stream: true });
      let index = pending.indexOf("\n");
      while (index >= 0) {
        log(`[${kind}] ${pending.slice(0, index)}`);
        pending = pending.slice(index + 1);
        index = pending.indexOf("\n");
      }
    }
    if (pending.length > 0) log(`[${kind}] ${pending}`);
  };
  void pump(proc.stdout as ReadableStream<Uint8Array> | null, "out");
  void pump(proc.stderr as ReadableStream<Uint8Array> | null, "err");

  const stop = async (): Promise<void> => {
    try {
      if (process.platform !== "win32") process.kill(-proc.pid, "SIGTERM");
      else proc.kill();
    } catch {
      // Already gone.
    }
    const exited = await Promise.race([
      proc.exited.then(() => true),
      delay(3000).then(() => false),
    ]);
    if (!exited) {
      try {
        if (process.platform !== "win32") process.kill(-proc.pid, "SIGKILL");
        else proc.kill();
      } catch {
        // Already gone.
      }
      await Promise.race([proc.exited, delay(2000)]);
    }
  };

  const request: FakeRailsHandle["request"] = async (pathOrUrl, init = {}) => {
    const url = pathOrUrl.startsWith("http") ? pathOrUrl : `${baseUrl}${pathOrUrl}`;
    const headers: Record<string, string> = { ...(init.headers ?? {}) };
    if (pathOrUrl.startsWith("/control")) {
      headers["x-fake-rails-control-token"] = secrets.controlToken;
    }
    if (init.body !== undefined) headers["content-type"] ??= "application/json";
    const response = await fetch(url, {
      method: init.method ?? "GET",
      headers,
      ...(init.body !== undefined ? { body: init.body } : {}),
      redirect: "manual",
    });
    return { status: response.status, bodyText: await response.text() };
  };

  // Wait for `/health` (plain HTTP) and surface an early exit immediately.
  const deadline = Date.now() + (options.healthTimeoutMs ?? 30_000);
  let healthy = false;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(`${baseUrl}/health`, {
        signal: AbortSignal.timeout(1000),
        redirect: "manual",
      });
      if (response.status === 200) {
        healthy = true;
        break;
      }
    } catch {
      // Not listening yet.
    }
    const exited = await Promise.race([
      proc.exited.then(() => true),
      delay(150).then(() => false),
    ]);
    if (exited) break;
  }
  if (!healthy) {
    await stop();
    throw new Error(
      `PARITY_FAKE_RAILS_START_FAILED on ${baseUrl}\n${redactedTail(logs.join("\n"), 30)}`,
    );
  }

  const findTransaction: FakeRailsHandle["findTransaction"] = async (input) => {
    const query = (url: string) => request(url);
    const byReferenceParams = new URLSearchParams({ reference: input.reference, limit: "5" });
    if (input.railCode) byReferenceParams.set("railCode", input.railCode);
    const byReference = await query(`/control/transactions?${byReferenceParams.toString()}`);
    if (byReference.status === 200) {
      const parsed = asRecord(JSON.parse(byReference.bodyText));
      const rows = Array.isArray(parsed.rows) ? parsed.rows : [];
      const match = rows
        .map(transactionFromRow)
        .find((row) => row && row.ourReference === input.reference);
      if (match) return match;
      const newest = rows
        .map(transactionFromRow)
        .filter((row): row is FakeRailsTransaction => row !== null)
        .sort((left, right) => String(right.createdAt ?? "").localeCompare(String(left.createdAt ?? "")))[0];
      if (newest) return newest;
    }
    // The core rail code and the emulator's canonical rail code differ for several gateways
    // (`lypay` -> `ly_pay`, `evo_pay` -> `evopay`, `moamalat_card` -> `moamalat`). If the filtered
    // lookup found nothing, retry by reference alone before falling back to the newest row.
    if (input.railCode) {
      const unfiltered = await query(
        `/control/transactions?reference=${encodeURIComponent(input.reference)}&limit=5`,
      );
      if (unfiltered.status === 200) {
        const parsed = asRecord(JSON.parse(unfiltered.bodyText));
        const rows = Array.isArray(parsed.rows) ? parsed.rows : [];
        const match = rows
          .map(transactionFromRow)
          .find((row) => row && row.ourReference === input.reference);
        if (match) return match;
      }
    }
    const latestUrl = input.railCode
      ? `/control/transactions?railCode=${encodeURIComponent(input.railCode)}&limit=10`
      : "/control/transactions?limit=10";
    const latest = await query(latestUrl);
    if (latest.status !== 200) return null;
    const parsed = asRecord(JSON.parse(latest.bodyText));
    const rows = Array.isArray(parsed.rows) ? parsed.rows : [];
    return (
      rows
        .map(transactionFromRow)
        .filter((row): row is FakeRailsTransaction => row !== null)
        .sort((left, right) => String(right.createdAt ?? "").localeCompare(String(left.createdAt ?? "")))[0] ??
      null
    );
  };

  const checkoutHelper: FakeRailsHandle["checkoutHelper"] = async (reference) => {
    const response = await request(
      `/control/checkout-helper/${encodeURIComponent(reference)}`,
    );
    if (response.status !== 200) return null;
    const parsed = asRecord(JSON.parse(response.bodyText));
    const secrets = asRecord(parsed.activeAttemptSecrets);
    const ourReference = stringOrNull(secrets.ourReference);
    if (!ourReference) return null;
    return {
      ourReference,
      providerReference: stringOrNull(secrets.providerReference),
      expectedOtp: stringOrNull(secrets.expectedOtp),
      collectionMode: String(secrets.collectionMode ?? ""),
      boundAccountIdentifier: stringOrNull(secrets.boundAccountIdentifier),
      canSimulateMobilePushOrQrApproval: secrets.canSimulateMobilePushOrQrApproval === true,
      qrPayload: stringOrNull(secrets.qrPayload),
      deepLinkUrl: stringOrNull(secrets.deepLinkUrl),
      redirectUrl: stringOrNull(secrets.redirectUrl),
    };
  };

  const simulateAction: FakeRailsHandle["simulateAction"] = async (reference, action) => {
    const response = await request(
      `/control/checkout-helper/${encodeURIComponent(reference)}/simulate-action`,
      { method: "POST", body: JSON.stringify({ action }) },
    );
    if (response.status !== 200) {
      throw new Error(
        `PARITY_FAKE_RAILS_SIMULATE_FAILED: ${reference}/${action} answered ${response.status}`,
      );
    }
  };

  return {
    baseUrl,
    port,
    dataDir,
    secrets,
    request,
    setPreset: async (railCode, preset) => {
      const response = await request(`/control/scenarios/preset/${encodeURIComponent(railCode)}/${preset}`, {
        method: "POST",
      });
      if (response.status !== 200) {
        throw new Error(
          `PARITY_FAKE_RAILS_PRESET_FAILED: ${railCode}/${preset} answered ${response.status}`,
        );
      }
    },
    putScenario: async (railCode, patch) => {
      const response = await request(`/control/scenarios/${encodeURIComponent(railCode)}`, {
        method: "PUT",
        body: JSON.stringify(patch),
      });
      if (response.status !== 200) {
        throw new Error(
          `PARITY_FAKE_RAILS_SCENARIO_FAILED: ${railCode} answered ${response.status}`,
        );
      }
    },
    resetScenarios: async () => {
      const response = await request("/control/scenarios/reset", { method: "POST" });
      if (response.status !== 200) {
        throw new Error(`PARITY_FAKE_RAILS_RESET_FAILED: answered ${response.status}`);
      }
    },
    findTransaction,
    checkoutHelper,
    simulateAction,
    logs: () => logs.slice(),
    stop: async () => {
      await stop();
      if (!process.env.PARITY_KEEP_FAKE_RAILS_DATA) {
        try {
          fs.rmSync(dataDir, { recursive: true, force: true });
        } catch {
          // Best effort.
        }
      }
    },
  };
};
