-- ============================================================================
-- System Finalization: Checkout state hydration & OTP resend limits
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

ALTER TABLE "payment_attempt_details"
  ADD COLUMN IF NOT EXISTS "client_action" jsonb;

ALTER TABLE "gateway_settings"
  ADD COLUMN IF NOT EXISTS "otp_resend_max_attempts" integer NOT NULL DEFAULT 3;

ALTER TABLE "payment_attempts"
  ADD COLUMN IF NOT EXISTS "otp_resend_attempts" integer NOT NULL DEFAULT 0;
