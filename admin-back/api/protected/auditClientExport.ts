import express from "express";
import { z } from "zod";
import { coreForward } from "../forward";

/**
 * S-SEC-13: audit the client-side copy/export surfaces. The browser still
 * produces the file; this endpoint only records who exported which record and
 * with which checklist, so the action is visible in the audit trail.
 */
export const CLIENT_EXPORT_SURFACES = [
  "USER_ACCESS_RECORD",
  "KYB_RECORD",
  "REPORT_EXECUTION_HISTORY",
  "REPORT_MIGRATION_QUEUE",
  "SANDBOX_SUMMARY",
  "SUMMARY_COPY",
] as const;

const clientExportSchema = z
  .object({
    surface: z.enum(CLIENT_EXPORT_SURFACES),
    entityType: z.string().trim().min(1).max(64).optional(),
    entityId: z.string().trim().min(1).max(64).optional(),
    format: z.enum(["CSV", "XLSX", "PDF", "JSON", "COPY"]).optional(),
    recordCount: z.number().int().min(0).max(10_000_000).optional(),
    checklist: z.array(z.string().trim().min(1).max(64)).max(10).optional(),
  })
  .strict();

const router = express.Router();

router.post(
  "/client-export",
  coreForward({
    method: "POST",
    path: () => "/internal/admin/audit/client-export",
    schema: clientExportSchema,
    status: 201,
  }),
);

export const auditClientExportRouter = router;
