-- Access roles, additive/direct authority overrides and lossless backfill.
--
-- Two-layer model:
--   * users.role stays the institutional governance track (domain checker routing,
--     AML confidentiality, Academy supervision and the sandbox JWT mirror keep working);
--   * access_roles + access_role_authorities + user_access_roles are the composable
--     authority bundles, and users.direct_authorities / users.denied_authorities are the
--     per-user additive/subtractive overrides.
--
-- users.authorities_map remains the materialized effective set read by every hot auth path.
-- Recomputing it from the two layers for every existing staff user must reproduce the exact
-- current set (zero privilege loss, zero escalation): what a user has but the system role does
-- not becomes a direct grant; what the system role has but the user does not becomes a deny.

SET lock_timeout = '5s';

CREATE TABLE IF NOT EXISTS "access_roles" (
    "id"                 UUID         NOT NULL,
    "slug"               TEXT         NOT NULL,
    "name"               TEXT         NOT NULL,
    "description"        TEXT         NOT NULL DEFAULT '',
    "governance_track"   "UserRole"   NULL,
    "default_is_maker"   BOOLEAN      NOT NULL DEFAULT false,
    "default_is_checker" BOOLEAN      NOT NULL DEFAULT false,
    "is_system"          BOOLEAN      NOT NULL DEFAULT false,
    "status"             TEXT         NOT NULL DEFAULT 'ACTIVE',
    "version"            INTEGER      NOT NULL DEFAULT 1,
    "created_by"         UUID         NULL,
    "updated_by"         UUID         NULL,
    "created_at"         TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at"         TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "access_roles_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "access_roles_status_check" CHECK ("status" IN ('ACTIVE', 'ARCHIVED')),
    CONSTRAINT "access_roles_slug_format_check" CHECK ("slug" ~ '^[a-z0-9][a-z0-9_-]{1,63}$'),
    CONSTRAINT "access_roles_governance_track_staff_check" CHECK (
        "governance_track" IS NULL OR "governance_track" IN (
            'GATEWAY_ADMIN', 'SECURITY_ADMIN', 'FINANCE',
            'OPERATOR', 'COMPLIANCE', 'MLRO', 'SUPPORT'
        )
    )
);

CREATE UNIQUE INDEX IF NOT EXISTS "access_roles_slug_key" ON "access_roles" ("slug");
CREATE UNIQUE INDEX IF NOT EXISTS "access_roles_name_lower_key" ON "access_roles" (LOWER("name"));
CREATE INDEX IF NOT EXISTS "access_roles_status_system_idx"
    ON "access_roles" ("status", "is_system");

CREATE TABLE IF NOT EXISTS "access_role_authorities" (
    "role_id"       UUID         NOT NULL,
    "authority_key" TEXT         NOT NULL,
    "created_at"    TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "access_role_authorities_pkey" PRIMARY KEY ("role_id", "authority_key"),
    CONSTRAINT "access_role_authorities_role_id_fkey"
        FOREIGN KEY ("role_id") REFERENCES "access_roles" ("id")
        ON DELETE CASCADE ON UPDATE CASCADE
);

CREATE INDEX IF NOT EXISTS "access_role_authorities_authority_key_idx"
    ON "access_role_authorities" ("authority_key", "role_id");

CREATE TABLE IF NOT EXISTS "user_access_roles" (
    "user_id"     UUID         NOT NULL,
    "role_id"     UUID         NOT NULL,
    "assigned_at" TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "assigned_by" UUID         NULL,

    CONSTRAINT "user_access_roles_pkey" PRIMARY KEY ("user_id", "role_id"),
    CONSTRAINT "user_access_roles_user_id_fkey"
        FOREIGN KEY ("user_id") REFERENCES "users" ("id")
        ON DELETE CASCADE ON UPDATE CASCADE,
    CONSTRAINT "user_access_roles_role_id_fkey"
        FOREIGN KEY ("role_id") REFERENCES "access_roles" ("id")
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE INDEX IF NOT EXISTS "user_access_roles_role_id_idx" ON "user_access_roles" ("role_id");

ALTER TABLE "users"
    ADD COLUMN IF NOT EXISTS "direct_authorities" JSONB NOT NULL DEFAULT '[]'::jsonb,
    ADD COLUMN IF NOT EXISTS "denied_authorities" JSONB NOT NULL DEFAULT '[]'::jsonb;

-- One open approval per access role is already enforced by the platform-wide
-- `approval_requests_one_open_subject_idx` (2026-12-09). No second index is needed.

-- ---------------------------------------------------------------------------------------------
-- Seven system roles, one per staff governance track.
-- ---------------------------------------------------------------------------------------------

INSERT INTO "access_roles"
    ("id", "slug", "name", "description", "governance_track", "default_is_maker",
     "default_is_checker", "is_system", "status", "version")
VALUES
    ('00000000-0000-4000-8000-0000000000a1', 'gateway_admin', 'Gateway Administrator',
     'Gateway, rail, route and settings administration.', 'GATEWAY_ADMIN', true, false, true, 'ACTIVE', 1),
    ('00000000-0000-4000-8000-0000000000a2', 'security_admin', 'Security Administrator',
     'Security, credentials, approvals and platform administration.', 'SECURITY_ADMIN', true, true, true, 'ACTIVE', 1),
    ('00000000-0000-4000-8000-0000000000a3', 'finance', 'Finance Officer',
     'Finance, cash-outs, pricing, velocity and reconciliation.', 'FINANCE', false, true, true, 'ACTIVE', 1),
    ('00000000-0000-4000-8000-0000000000a4', 'operator', 'Operations Officer',
     'Transaction monitoring, operator cases and onboarding support.', 'OPERATOR', true, false, true, 'ACTIVE', 1),
    ('00000000-0000-4000-8000-0000000000a5', 'compliance', 'Compliance Officer',
     'KYB, compliance reviews and AML drafting.', 'COMPLIANCE', false, true, true, 'ACTIVE', 1),
    ('00000000-0000-4000-8000-0000000000a6', 'mlro', 'MLRO',
     'AML decisions, regulatory filing and confidential case release.', 'MLRO', false, true, true, 'ACTIVE', 1),
    ('00000000-0000-4000-8000-0000000000a7', 'support', 'Support Officer',
     'Read-only merchant and transaction support.', 'SUPPORT', false, false, true, 'ACTIVE', 1)
ON CONFLICT ("id") DO NOTHING;

-- ---------------------------------------------------------------------------------------------
-- System role authority baseline (mirrors cli/admin.rs::role_authorities()).
-- ---------------------------------------------------------------------------------------------

INSERT INTO "access_role_authorities" ("role_id", "authority_key")
SELECT role_id, unnest(authorities)
FROM (VALUES
    ('00000000-0000-4000-8000-0000000000a1'::uuid, ARRAY[
        'gateway:read','gateway:write','gateway:test','settings:read','settings:write','report_engine:run'
    ]::text[]),
    ('00000000-0000-4000-8000-0000000000a2'::uuid, ARRAY[
        'security:read','security:write','credential:read','credential:write','settings:read',
        'settings:write','system:storage:read','system:storage:admin','system:storage:legal-hold',
        'approval:read','approval:check','approval:write','report_engine:run'
    ]::text[]),
    ('00000000-0000-4000-8000-0000000000a3'::uuid, ARRAY[
        'finance:read','finance:write','commission:write','cashout:review','dispute:read',
        'dispute:write','reconciliation:read','reconciliation:write','velocity:read','velocity:write',
        'approval:read','approval:check','approval:write','case:read','operator:read','report_engine:run'
    ]::text[]),
    ('00000000-0000-4000-8000-0000000000a4'::uuid, ARRAY[
        'attempt:read','attempt:inquire','case:read','case:write','merchant:read','kyb:read',
        'kyb:write','report_engine:run'
    ]::text[]),
    ('00000000-0000-4000-8000-0000000000a5'::uuid, ARRAY[
        'compliance:read','compliance:write','aml:review','report:review','aml.read_confidential',
        'approval:read','approval:check','approval:write','case:read','operator:read',
        'merchant:read','merchant:write','kyb:read','kyb:write','report_engine:run'
    ]::text[]),
    ('00000000-0000-4000-8000-0000000000a6'::uuid, ARRAY[
        'aml:read','aml:write','aml:release','report:approve','aml.read_confidential',
        'approval:read','approval:check','approval:write','case:read','operator:read',
        'merchant:read','kyb:read','kyb:write','report_engine:run'
    ]::text[]),
    ('00000000-0000-4000-8000-0000000000a7'::uuid, ARRAY[
        'merchant:read','attempt:read','case:read','report_engine:run'
    ]::text[])
) AS seed(role_id, authorities)
ON CONFLICT ("role_id", "authority_key") DO NOTHING;

-- ---------------------------------------------------------------------------------------------
-- Lossless backfill.
-- ---------------------------------------------------------------------------------------------

INSERT INTO "user_access_roles" ("user_id", "role_id")
SELECT u."id", ar."id"
FROM "users" u
JOIN "access_roles" ar
  ON ar."is_system" = true
 AND ar."slug" = lower(u."role"::text)
WHERE u."merchant_id" IS NULL
ON CONFLICT ("user_id", "role_id") DO NOTHING;

WITH "current_keys" AS (
    SELECT u."id" AS "user_id", keys."k"
    FROM "users" u
    CROSS JOIN LATERAL (
        SELECT jsonb_array_elements_text(
            CASE WHEN jsonb_typeof(u."authorities_map") = 'array'
                 THEN u."authorities_map" ELSE '[]'::jsonb END
        ) AS "k"
        UNION ALL
        SELECT entry."key"
        FROM jsonb_each(
            CASE WHEN jsonb_typeof(u."authorities_map") = 'object'
                 THEN u."authorities_map" ELSE '{}'::jsonb END
        ) AS entry("key", "value")
        WHERE entry."value" = 'true'::jsonb
    ) AS keys
    WHERE u."merchant_id" IS NULL
)
UPDATE "users" u
SET "direct_authorities" = COALESCE((
        SELECT jsonb_agg(DISTINCT k."k" ORDER BY k."k")
        FROM "current_keys" k
        WHERE k."user_id" = u."id"
          AND k."k" NOT IN (
              SELECT ara."authority_key"
              FROM "access_role_authorities" ara
              JOIN "access_roles" ar ON ar."id" = ara."role_id"
              WHERE ar."is_system" = true AND ar."slug" = lower(u."role"::text)
          )
    ), '[]'::jsonb),
    "denied_authorities" = COALESCE((
        SELECT jsonb_agg(ara."authority_key" ORDER BY ara."authority_key")
        FROM "access_role_authorities" ara
        JOIN "access_roles" ar ON ar."id" = ara."role_id"
        WHERE ar."is_system" = true
          AND ar."slug" = lower(u."role"::text)
          AND NOT EXISTS (
              SELECT 1 FROM "current_keys" k
              WHERE k."user_id" = u."id" AND k."k" = ara."authority_key"
          )
    ), '[]'::jsonb)
WHERE u."merchant_id" IS NULL;

-- The governance track itself is not duplicated into the new deny list when it was never
-- materialized in authorities_map; only authorities explicitly absent are denied.

RESET lock_timeout;
