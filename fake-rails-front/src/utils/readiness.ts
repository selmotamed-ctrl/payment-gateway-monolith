import type { ReadyResponse } from "@/types/api";
import type { ReadinessProbe } from "@/utils/api";

export const readinessStatus = (data: ReadyResponse | null | undefined, httpStatus?: number): string => {
  if (!data) return httpStatus ? `HTTP ${httpStatus}` : "—";
  if (typeof data.status === "string" && data.status) return data.status;
  return data.ready === true ? "ready" : "not_ready";
};

export const readinessDetail = (
  probe: Pick<ReadinessProbe, "data" | "status" | "error">,
  fallbackService = "fake-rails-back",
): string => {
  const data = probe.data;
  if (!data) return probe.error?.message ?? `HTTP ${probe.status}`;
  const store = data.store?.mode ?? data.storeMode ?? "unknown";
  const schema = data.store?.schemaVersion ?? data.schemaVersion ?? "—";
  const latest = data.store?.latestSchemaVersion ?? data.latestSchemaVersion ?? "—";
  return `${data.service ?? fallbackService} · ${readinessStatus(data, probe.status)} · ${store} · schema ${schema}/${latest}`;
};

export interface ReadinessQueueRow {
  key: string;
  value: number;
}

export const readinessQueueRows = (data: ReadyResponse | null | undefined): ReadinessQueueRow[] => [
  { key: "Queued webhooks", value: data?.queues?.webhooksQueued ?? 0 },
  { key: "Failed webhooks", value: data?.queues?.webhooksFailed ?? 0 },
  { key: "Idempotency in progress", value: data?.queues?.idempotencyInProgress ?? 0 },
  { key: "Idempotency completed", value: data?.queues?.idempotencyCompleted ?? 0 },
  { key: "Pending transactions", value: data?.queues?.pendingTransactions ?? 0 },
];

export interface ReadinessLoopRow {
  key: string;
  enabled: boolean;
  ticks: number;
  lastRunAtMs: number;
}

export const readinessLoopRows = (data: ReadyResponse | null | undefined): ReadinessLoopRow[] => [
  {
    key: "Auto-approval loop",
    enabled: data?.loops?.autoApproval?.enabled === true,
    ticks: data?.loops?.autoApproval?.ticks ?? 0,
    lastRunAtMs: data?.loops?.autoApproval?.lastRunAtMs ?? 0,
  },
  {
    key: "Hold sweep loop",
    enabled: data?.loops?.holdSweep?.enabled === true,
    ticks: data?.loops?.holdSweep?.ticks ?? 0,
    lastRunAtMs: data?.loops?.holdSweep?.lastRunAtMs ?? 0,
  },
];

export const formatLoopTick = (row: ReadinessLoopRow): string =>
  `${row.ticks} ticks${row.lastRunAtMs > 0 ? ` · ${new Date(row.lastRunAtMs).toISOString()}` : ""}`;
