/**
 * Binary resolution for the dual-database replay.
 *
 * The harness never runs `cargo build`. It prefers a release binary under `backend-rs/target/release`
 * and falls back to `cargo run` (a warm developer cache) exactly like `edge-launcher.ts`. CI should
 * build the binaries first so a parity run cannot spend its budget compiling.
 */

import fs from "node:fs";
import path from "node:path";

const HERE = path.resolve(import.meta.dir);
export const REPO_ROOT = path.resolve(HERE, "../../..");
export const BACKEND_RS_ROOT = path.join(REPO_ROOT, "backend-rs");

export const bunBinary = (): string => {
  const executable = process.execPath;
  return path.basename(executable).startsWith("bun") ? executable : "bun";
};

const releaseBinary = (name: string): string =>
  path.join(BACKEND_RS_ROOT, "target", "release", name);

/** `core-rs` command prefix (without subcommand). */
export const resolveCoreRsCommand = (): { command: string[]; cwd: string; fallback: boolean } => {
  const configured = process.env.PARITY_RS_CORE_BIN;
  if (configured) {
    return { command: [configured], cwd: BACKEND_RS_ROOT, fallback: false };
  }
  const release = releaseBinary("core-rs");
  if (fs.existsSync(release)) {
    return { command: [release], cwd: BACKEND_RS_ROOT, fallback: false };
  }
  return {
    command: ["cargo", "run", "-q", "-p", "core-rs", "--"],
    cwd: BACKEND_RS_ROOT,
    fallback: true,
  };
};

/** `fake-rails-rs` command prefix (without subcommand). */
export const resolveFakeRailsCommand = (): {
  command: string[];
  cwd: string;
  fallback: boolean;
} => {
  const configured = process.env.PARITY_FAKE_RAILS_BIN;
  if (configured) {
    return { command: [configured], cwd: BACKEND_RS_ROOT, fallback: false };
  }
  const release = releaseBinary("fake-rails-rs");
  if (fs.existsSync(release)) {
    return { command: [release], cwd: BACKEND_RS_ROOT, fallback: false };
  }
  return {
    command: ["cargo", "run", "-q", "-p", "fake-rails-rs", "--"],
    cwd: BACKEND_RS_ROOT,
    fallback: true,
  };
};

/** The TypeScript core entrypoint (`bun core-back/index.ts`). */
export const tsCoreCommand = (): { command: string[]; cwd: string } => ({
  command: [bunBinary(), path.join(REPO_ROOT, "core-back", "index.ts")],
  cwd: REPO_ROOT,
});

/** A non-secret description of the selected implementation. */
export const describeCoreRsCommand = (): Record<string, unknown> => {
  const resolved = resolveCoreRsCommand();
  return {
    command: resolved.command.map((part) => path.basename(part)),
    fallback: resolved.fallback,
    releaseBinary: fs.existsSync(releaseBinary("core-rs")),
  };
};

export const describeFakeRailsCommand = (): Record<string, unknown> => {
  const resolved = resolveFakeRailsCommand();
  return {
    command: resolved.command.map((part) => path.basename(part)),
    fallback: resolved.fallback,
    releaseBinary: fs.existsSync(releaseBinary("fake-rails-rs")),
  };
};
