import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";

/**
 * S-SEC-13: a client-side export or copy has happened; record it server-side.
 *
 * The browser already produced the file/clipboard content, so a failed audit
 * call must never turn a successful copy into an error: the promise is
 * deliberately swallowed and the action is retried on the next export.
 */
export type ClientExportSurface =
  | "USER_ACCESS_RECORD"
  | "KYB_RECORD"
  | "REPORT_EXECUTION_HISTORY"
  | "REPORT_MIGRATION_QUEUE"
  | "SANDBOX_SUMMARY"
  | "SUMMARY_COPY";

export interface ClientExportAuditInput {
  surface: ClientExportSurface;
  entityType?: string;
  entityId?: string;
  format?: "CSV" | "XLSX" | "PDF" | "JSON" | "COPY";
  recordCount?: number;
  checklist?: string[];
}

export const auditClientExport = async (input: ClientExportAuditInput): Promise<void> => {
  try {
    await api.post(urlsMap.auditClientExport, input);
  } catch {
    // Client-side row hygiene only: the copy/export already succeeded.
  }
};
