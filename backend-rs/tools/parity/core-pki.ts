/**
 * mTLS material for a dual-core replay.
 *
 * Both cores must present the same internal CA and accept the same edge client certificates, so
 * the harness reuses the repository's own generator
 * (`core-back/scripts/generate-mtls-certs.ts`) instead of inventing certificate profiles. That is
 * also the generator the TypeScript core documents at boot, and it emits exactly the files the
 * edge CN table expects: `core-back`, `admin-back`, `merchant-back`, `checkout-back`.
 *
 * `PARITY_CORE_PKI_DIR` reuses a prepared directory (`internal-ca.crt`, `core-back.crt/key`,
 * `<edge>-client.crt/key`). Otherwise a fresh directory is generated under `PARITY_TMP_DIR`
 * (default `/tmp/opencode`) and removed by the caller unless `PARITY_KEEP_PKI` is set.
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const REPO_ROOT = path.resolve(import.meta.dir, "../../..");
const GENERATOR = path.join(REPO_ROOT, "core-back", "scripts", "generate-mtls-certs.ts");

export type CoreChannelName = "admin" | "merchant" | "checkout";

export interface CorePki {
  dir: string;
  ca: string;
  serverCert: string;
  serverKey: string;
  client: Record<CoreChannelName, { cert: string; key: string }>;
}

const REQUIRED = [
  "internal-ca.crt",
  "core-back.crt",
  "core-back.key",
  "admin-back-client.crt",
  "admin-back-client.key",
  "merchant-back-client.crt",
  "merchant-back-client.key",
  "checkout-back-client.crt",
  "checkout-back-client.key",
] as const;

const tmpRoot = (): string => {
  const root = process.env.PARITY_TMP_DIR ?? "/tmp/opencode";
  fs.mkdirSync(root, { recursive: true });
  return root;
};

const fromDirectory = (dir: string): CorePki => {
  const missing = REQUIRED.filter((file) => !fs.existsSync(path.join(dir, file)));
  if (missing.length > 0) {
    throw new Error(
      `PARITY_CORE_PKI_INCOMPLETE: ${dir} is missing ${missing.join(", ")}; ` +
        "run `cd core-back && bun run generate-mtls-certs` with MTLS_CERT_DIR pointing at this directory",
    );
  }
  return {
    dir,
    ca: path.join(dir, "internal-ca.crt"),
    serverCert: path.join(dir, "core-back.crt"),
    serverKey: path.join(dir, "core-back.key"),
    client: {
      admin: {
        cert: path.join(dir, "admin-back-client.crt"),
        key: path.join(dir, "admin-back-client.key"),
      },
      merchant: {
        cert: path.join(dir, "merchant-back-client.crt"),
        key: path.join(dir, "merchant-back-client.key"),
      },
      checkout: {
        cert: path.join(dir, "checkout-back-client.crt"),
        key: path.join(dir, "checkout-back-client.key"),
      },
    },
  };
};

/**
 * Load `PARITY_CORE_PKI_DIR` or generate a fresh set with the repository generator.
 *
 * The directory is created with 0700 by the generator. Keys are never read or printed here; only
 * their paths are returned.
 */
export const loadOrCreateCorePki = (): CorePki => {
  const configured = process.env.PARITY_CORE_PKI_DIR;
  if (configured) return fromDirectory(path.resolve(configured));

  if (!fs.existsSync(GENERATOR)) {
    throw new Error(
      `PARITY_PKI_GENERATOR_MISSING: ${GENERATOR} does not exist; ` +
        "point PARITY_CORE_PKI_DIR at a prepared certificate directory",
    );
  }
  const dir = fs.mkdtempSync(path.join(tmpRoot(), "pg-dual-db-pki-"));
  try {
    execFileSync(process.execPath, [GENERATOR], {
      cwd: path.join(REPO_ROOT, "core-back"),
      env: {
        ...process.env,
        MTLS_CERT_DIR: dir,
        MTLS_CERT_DAYS: process.env.MTLS_CERT_DAYS ?? "2",
      },
      stdio: ["ignore", "pipe", "pipe"],
    });
  } catch (error) {
    fs.rmSync(dir, { recursive: true, force: true });
    const stderr = (error as { stderr?: Buffer }).stderr?.toString("utf8") ?? "";
    throw new Error(
      `PARITY_PKI_GENERATION_FAILED: ${(error as Error).message}${stderr ? `: ${stderr.trim()}` : ""}`,
    );
  }
  return fromDirectory(dir);
};

/** Remove a generated directory; a reused `PARITY_CORE_PKI_DIR` is left alone. */
export const disposeCorePki = (pki: CorePki): void => {
  if (process.env.PARITY_CORE_PKI_DIR || process.env.PARITY_KEEP_PKI) return;
  if (!path.resolve(pki.dir).startsWith(path.resolve(tmpRoot()))) return;
  try {
    fs.rmSync(pki.dir, { recursive: true, force: true });
  } catch {
    // Best effort; a leftover temporary certificate directory is not a failure.
  }
};

/** True when the process is running under Bun (the harness is a Bun tool). */
export const isBunRuntime = (): boolean =>
  typeof (globalThis as { Bun?: unknown }).Bun !== "undefined";

/** The OS temporary root, exposed for tests and report summaries. */
export const parityTmpRoot = (): string => tmpRoot();

/**
 * A stable, non-secret description of the certificate set for the report. No key material and no
 * private path is included.
 */
export const describeCorePki = (pki: CorePki): Record<string, string> => ({
  source: process.env.PARITY_CORE_PKI_DIR ? "PARITY_CORE_PKI_DIR" : "generated",
  directory: process.env.PARITY_KEEP_PKI || process.env.PARITY_CORE_PKI_DIR ? pki.dir : "<temporary>",
  ca: "payment-gateway-internal-ca",
  serverCommonName: "core-back",
  clientCommonNames: "admin-back,merchant-back,checkout-back",
  host: os.hostname(),
});
