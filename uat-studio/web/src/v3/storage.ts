// sessionStorage helpers keyed by the active run so reloads/tab switches keep tester input.

export function runStorageKey(runId: string, suffix: string): string {
  return `uat.v3.run.${runId}.${suffix}`;
}

export function readSessionJson<T>(key: string, fallback: T): T {
  try {
    const raw = globalThis.sessionStorage?.getItem(key);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as T;
    return parsed === null || parsed === undefined ? fallback : parsed;
  } catch {
    return fallback;
  }
}

export function writeSessionJson(key: string, value: unknown): void {
  try {
    globalThis.sessionStorage?.setItem(key, JSON.stringify(value));
  } catch {
    // Storage may be unavailable (private mode, quota); persistence is best-effort.
  }
}
