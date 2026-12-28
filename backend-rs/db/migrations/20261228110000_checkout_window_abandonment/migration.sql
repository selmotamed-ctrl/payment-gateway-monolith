-- Per-document identifiers are random, contain no payer data, and live only with the attempt.
SET lock_timeout = '5s';
ALTER TABLE payment_attempts
    ADD COLUMN IF NOT EXISTS checkout_open_views text[] NOT NULL DEFAULT '{}',
    ADD COLUMN IF NOT EXISTS checkout_closed_views text[] NOT NULL DEFAULT '{}',
    ADD COLUMN IF NOT EXISTS checkout_abandon_at timestamp(3);
