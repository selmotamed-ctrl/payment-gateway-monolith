import { AsyncLocalStorage } from "node:async_hooks";

/**
 * Per-request storage telemetry. The read helper records which store served a
 * query and the middleware exposes it as `x-pg-served-by` so a two-machine
 * gate can prove replica routing without parsing logs.
 */
export interface StorageTelemetryContext {
  response?: { setHeader(name: string, value: string): unknown };
  servedBy?: string;
  minLsn?: string;
  /** S-OPS-01 `dbQueries`: SQL statements counted while serving this request. */
  dbQueries?: number;
  /** S-OPS-01 `dbDurationMs`: time spent in those statements. */
  dbDurationMs?: number;
}

export const storageTelemetry = new AsyncLocalStorage<StorageTelemetryContext>();

/** Record SQL work for the current request (a no-op outside a request context). */
export const recordDbQueries = (count: number, durationMs: number): void => {
  const store = storageTelemetry.getStore();
  if (!store || count <= 0) return;
  store.dbQueries = (store.dbQueries ?? 0) + count;
  store.dbDurationMs = (store.dbDurationMs ?? 0) + Math.max(0, durationMs);
};

/** Read the counters for the access-log row. */
export const accessLogDbStats = (): { dbQueries: number; dbDurationMs: number } => {
  const store = storageTelemetry.getStore();
  return {
    dbQueries: store?.dbQueries ?? 0,
    dbDurationMs: Math.round(store?.dbDurationMs ?? 0),
  };
};

export const recordReadSource = (servedBy: string, minLsn?: string): void => {
  const store = storageTelemetry.getStore();
  if (!store) return;
  store.servedBy = servedBy;
  if (minLsn) store.minLsn = minLsn;
  store.response?.setHeader("x-pg-served-by", servedBy);
  if (minLsn) store.response?.setHeader("x-pg-min-lsn", minLsn);
};
