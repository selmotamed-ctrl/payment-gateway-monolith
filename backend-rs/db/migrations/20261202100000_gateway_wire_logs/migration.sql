SET lock_timeout = '5s';

-- F3: Gateway HTTP wire logs (PII-redacted) + regulatory report correction lineage.
CREATE TABLE IF NOT EXISTS "gateway_wire_logs" (
  "id" uuid PRIMARY KEY DEFAULT uuidv7(),
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  "attempt_id" uuid,
  "gateway_id" uuid,
  "route_id" uuid,
  "phase" text NOT NULL,
  "method" text NOT NULL,
  "url" text NOT NULL,
  "request_headers_json" jsonb NOT NULL DEFAULT '{}'::jsonb,
  "request_body_redacted" text,
  "response_status" integer,
  "response_headers_json" jsonb,
  "response_body_redacted" text,
  "latency_ms" integer,
  "error_code" text
);

CREATE INDEX IF NOT EXISTS "gateway_wire_logs_attempt_created_idx"
  ON "gateway_wire_logs" ("attempt_id", "created_at" DESC);

CREATE INDEX IF NOT EXISTS "gateway_wire_logs_created_idx"
  ON "gateway_wire_logs" ("created_at" DESC);

ALTER TABLE "regulatory_reports"
  ADD COLUMN IF NOT EXISTS "corrected_from_report_id" uuid;
