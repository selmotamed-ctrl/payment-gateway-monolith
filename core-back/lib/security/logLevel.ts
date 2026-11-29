/**
 * S-OPS-04: honour `LOG_LEVEL` (the TS env schema has always declared it; the request logger used
 * to ignore it).
 *
 * `RUST_LOG` is a Rust-only knob; on the TS side the precedence is `LOG_LEVEL` (default `info`).
 * An unknown value falls back to `info` rather than throwing.
 */
export type LogLevel = "debug" | "info" | "warn" | "error";

const RANK: Record<LogLevel, number> = {
  debug: 10,
  info: 20,
  warn: 30,
  error: 40,
};

/** Normalise a configured value (`WARN`, `verbose`, undefined) to a known level. */
export const normaliseLogLevel = (value: string | null | undefined): LogLevel => {
  const normalised = (value ?? "").trim().toLowerCase();
  return normalised === "debug" || normalised === "info" || normalised === "warn" || normalised === "error"
    ? normalised
    : "info";
};

/** The process `LOG_LEVEL`. */
export const configuredLogLevel = (): LogLevel => normaliseLogLevel(process.env.LOG_LEVEL);

/** True when a message at `level` should be emitted under `configured`. */
export const shouldLog = (configured: LogLevel, level: LogLevel): boolean =>
  RANK[level] >= RANK[configured];

/** The level of one finished request: 5xx/errors → error, 4xx/warnings → warn, else info. */
export const requestLogLevel = (
  statusCode: number,
  hasErrors: boolean,
  hasWarnings: boolean,
): LogLevel => {
  if (hasErrors || statusCode >= 500) return "error";
  if (hasWarnings || statusCode >= 400) return "warn";
  return "info";
};
