/**
 * Child-process helper for the dual-database replay.
 *
 * The harness starts migrations, seeders, Fake Rails and both cores. Every command is captured,
 * time-limited and redacted before it can reach a log or a report. The helper never shells out
 * through a string: commands are argument arrays, so a database URL never becomes shell syntax.
 */

import { redactedTail } from "./redact";

export interface CommandResult {
  command: string[];
  code: number;
  stdout: string;
  stderr: string;
  durationMs: number;
  timedOut: boolean;
}

export interface CommandOptions {
  command: string[];
  cwd?: string;
  env?: Record<string, string | undefined>;
  timeoutMs?: number;
  /** Optional per-line sink (already redacted by the caller if needed). */
  onLine?: (line: string, stream: "stdout" | "stderr") => void;
}

const stringEnv = (source: Record<string, string | undefined>): Record<string, string> => {
  const output: Record<string, string> = {};
  for (const [key, value] of Object.entries(source)) {
    if (value !== undefined) output[key] = value;
  }
  return output;
};

const pump = async (
  stream: ReadableStream<Uint8Array> | null,
  onLine: ((line: string, stream: "stdout" | "stderr") => void) | undefined,
  kind: "stdout" | "stderr",
): Promise<string> => {
  if (!stream) return "";
  const decoder = new TextDecoder();
  let text = "";
  let pending = "";
  for await (const chunk of stream) {
    const decoded = decoder.decode(chunk, { stream: true });
    text += decoded;
    if (!onLine) continue;
    pending += decoded;
    let index = pending.indexOf("\n");
    while (index >= 0) {
      onLine(pending.slice(0, index), kind);
      pending = pending.slice(index + 1);
      index = pending.indexOf("\n");
    }
  }
  if (pending.length > 0 && onLine) onLine(pending, kind);
  return text;
};

/**
 * Run one command. A timeout kills the whole process group; the result still carries the captured
 * output so the caller can show the last lines.
 */
export const runCommand = async (options: CommandOptions): Promise<CommandResult> => {
  const started = Date.now();
  const timeoutMs = options.timeoutMs ?? 180_000;
  const proc = Bun.spawn({
    cmd: options.command,
    cwd: options.cwd,
    env: { ...stringEnv(process.env), ...stringEnv(options.env ?? {}) },
    stdout: "pipe",
    stderr: "pipe",
    stdin: "ignore",
    detached: process.platform !== "win32",
  });

  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    try {
      if (process.platform !== "win32") process.kill(-proc.pid, "SIGKILL");
      else proc.kill();
    } catch {
      // Already gone.
    }
  }, timeoutMs);

  const [stdout, stderr] = await Promise.all([
    pump(proc.stdout as ReadableStream<Uint8Array> | null, options.onLine, "stdout"),
    pump(proc.stderr as ReadableStream<Uint8Array> | null, options.onLine, "stderr"),
  ]);
  const code = await proc.exited;
  clearTimeout(timer);
  return {
    command: options.command,
    code,
    stdout,
    stderr,
    durationMs: Date.now() - started,
    timedOut,
  };
};

/** Run a command that must succeed; on failure throw a redacted tail of both streams. */
export const runChecked = async (
  options: CommandOptions & { label: string },
): Promise<CommandResult> => {
  const result = await runCommand(options);
  if (result.code === 0 && !result.timedOut) return result;
  const detail = redactedTail([result.stdout, result.stderr].filter(Boolean).join("\n"));
  throw new Error(
    `${options.label} failed (exit ${result.code}${result.timedOut ? ", timed out" : ""})` +
      `: ${options.command.join(" ")}${detail ? `\n${detail}` : ""}`,
  );
};

/** A defensive check for a database name used in DDL (quoted identifiers cannot be parameterised). */
export const isSafeDatabaseName = (name: string): boolean =>
  /^[a-z][a-z0-9_]{0,62}$/.test(name);

/** A short, non-secret command label for reports (the binary/script name only). */
export const commandLabel = (command: string[]): string =>
  command
    .map((part) => part.split(/[\\/]/).pop() ?? part)
    .slice(0, 4)
    .join(" ");
