/**
 * Start a real TypeScript or Rust core on loopback for the dual-database replay.
 *
 * The core is not a test double: it is `bun core-back/index.ts` and `core-rs serve` with a real
 * database, a real internal CA and the same Fake Rails control plane. `/health` is polled over
 * mTLS with the checkout-back client certificate; the server certificate is verified against the
 * generated CA (no `--insecure` shortcut).
 */

import { httpRequest, type TlsMaterial } from "./http-client";
import { redactedTail, redactText } from "./redact";
import { resolveCoreRsCommand, tsCoreCommand } from "./binaries";
import type { CoreChannelName, CorePki } from "./core-pki";
import { freePort } from "./edge-launcher";

export type CoreImplementation = "ts" | "rs";

export interface CoreRequestInit {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
  channel?: CoreChannelName;
  timeoutMs?: number;
}

export interface CoreHandle {
  implementation: CoreImplementation;
  baseUrl: string;
  port: number;
  pid: number;
  command: string[];
  request: (pathOrUrl: string, init?: CoreRequestInit) => Promise<{
    status: number;
    headers: Record<string, string | string[]>;
    bodyText: string;
  }>;
  logs: () => string[];
  stop: () => Promise<void>;
}

export interface StartCoreOptions {
  implementation: CoreImplementation;
  env: Record<string, string | undefined>;
  pki: CorePki;
  port?: number;
  healthTimeoutMs?: number;
  stopTimeoutMs?: number;
}

const delay = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });

const stringEnv = (source: Record<string, string | undefined>): Record<string, string> => {
  const output: Record<string, string> = {};
  for (const [key, value] of Object.entries(source)) {
    if (value !== undefined) output[key] = value;
  }
  return output;
};

const clientTls = (pki: CorePki, channel: CoreChannelName): TlsMaterial => ({
  ca: pki.ca,
  cert: pki.client[channel].cert,
  key: pki.client[channel].key,
  rejectUnauthorized: true,
});

const fetchHealth = async (baseUrl: string, pki: CorePki): Promise<boolean> => {
  try {
    const response = await httpRequest(
      `${baseUrl}/health`,
      { method: "GET", headers: { accept: "application/json" }, timeoutMs: 2500 },
      clientTls(pki, "checkout"),
    );
    return response.status === 200;
  } catch {
    return false;
  }
};

export const startCore = async (options: StartCoreOptions): Promise<CoreHandle> => {
  const implementation = options.implementation;
  const port = options.port ?? (await freePort());
  const resolved =
    implementation === "ts"
      ? { ...tsCoreCommand(), command: [...tsCoreCommand().command] }
      : (() => {
          const base = resolveCoreRsCommand();
          return { command: [...base.command, "serve"], cwd: base.cwd };
        })();
  const logs: string[] = [];
  const log = (line: string): void => {
    const clean = redactText(line);
    if (clean.trim().length === 0) return;
    logs.push(clean);
    if (logs.length > 500) logs.splice(0, logs.length - 500);
  };

  log(`$ ${resolved.command.join(" ")} (cwd ${resolved.cwd})`);
  const proc = Bun.spawn({
    cmd: resolved.command,
    cwd: resolved.cwd,
    env: {
      ...stringEnv(process.env),
      ...stringEnv(options.env),
      PORT: String(port),
      HOST: "127.0.0.1",
      NODE_ENV: options.env.NODE_ENV ?? "development",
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

  const baseUrl = `https://127.0.0.1:${port}`;
  const handle: CoreHandle = {
    implementation,
    baseUrl,
    port,
    pid: proc.pid,
    command: resolved.command,
    request: async (pathOrUrl, init = {}) => {
      const url = pathOrUrl.startsWith("http") ? pathOrUrl : `${baseUrl}${pathOrUrl}`;
      const response = await httpRequest(
        url,
        {
          method: init.method ?? "GET",
          headers: init.headers ?? {},
          ...(init.body !== undefined ? { body: init.body } : {}),
          ...(init.timeoutMs !== undefined ? { timeoutMs: init.timeoutMs } : {}),
        },
        clientTls(options.pki, init.channel ?? "checkout"),
      );
      return {
        status: response.status,
        headers: response.headers,
        bodyText: response.bodyText,
      };
    },
    logs: () => logs.slice(),
    stop: async () => {
      try {
        if (process.platform !== "win32") process.kill(-proc.pid, "SIGTERM");
        else proc.kill();
      } catch {
        // Already gone.
      }
      const timeout = options.stopTimeoutMs ?? 8000;
      const exited = await Promise.race([
        proc.exited.then(() => true),
        delay(timeout).then(() => false),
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
    },
  };

  const deadline = Date.now() + (options.healthTimeoutMs ?? 120_000);
  while (Date.now() < deadline) {
    if (await fetchHealth(baseUrl, options.pki)) return handle;
    const exited = await Promise.race([
      proc.exited.then(() => true),
      delay(200).then(() => false),
    ]);
    if (exited) {
      await handle.stop();
      throw new Error(
        `PARITY_CORE_START_FAILED: ${implementation} core exited before /health answered on ${baseUrl}\n` +
          redactedTail(logs.join("\n"), 40),
      );
    }
  }
  await handle.stop();
  throw new Error(
    `PARITY_CORE_START_TIMEOUT: ${implementation} core did not answer /health on ${baseUrl}\n` +
      redactedTail(logs.join("\n"), 40),
  );
};

/**
 * Environment shared by both cores. It is deliberately minimal: no Redis, no audit/log cluster,
 * no object-storage daemon. The local filesystem vault and in-process fallbacks are the documented
 * development path.
 */
export const coreEnvironment = (input: {
  databaseUrl: string;
  masterKey: string;
  pki: CorePki;
  fakeRails: { publicBaseUrl: string; controlToken: string; allowedHosts: string };
  release: string;
}): Record<string, string> => ({
  DATABASE_URL: input.databaseUrl,
  KMS_MASTER_KEY: input.masterKey,
  EXECUTION_PLANE: "SANDBOX",
  NODE_ENV: "development",
  APP_RELEASE: input.release,
  APP_COMMIT: "parity",
  PGBOUNCER_ENABLED: "false",
  WORKER_ENABLED: "false",
  WORKER_BACKGROUND_JOBS_ENABLED: "false",
  WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY: "true",
  MTLS_REQUIRED: "true",
  MTLS_CA_CERT_PATH: input.pki.ca,
  MTLS_SERVER_CERT_PATH: input.pki.serverCert,
  MTLS_SERVER_KEY_PATH: input.pki.serverKey,
  OBJECT_STORAGE_ROOT_DIR: process.env.PARITY_OBJECT_STORAGE_DIR ?? "/tmp/opencode/pg-parity-objects",
  OBJECT_STORAGE_KEK_KEYRING: `v1:${"ab".repeat(32)}`,
  OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED: "false",
  FAKE_RAILS_ENABLED: "true",
  FAKE_RAILS_CONTROL_URL: input.fakeRails.publicBaseUrl,
  FAKE_RAILS_CONTROL_TOKEN: input.fakeRails.controlToken,
  FAKE_RAILS_PUBLIC_BASE_URL: input.fakeRails.publicBaseUrl,
  FAKE_RAILS_BROWSER_BASE_URL: input.fakeRails.publicBaseUrl,
  FAKE_RAILS_ALLOWED_HOSTS: input.fakeRails.allowedHosts,
  ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST: "true",
  PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE: "false",
  IS_TEST_SERVER: "true",
  BASE_CURRENCY: "LYD",
  LOG_LEVEL: "warn",
});
