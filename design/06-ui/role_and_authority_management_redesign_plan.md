# Role & Authority Management Redesign & Extension Plan

- **Status:** FUTURE (approved design plan, 2026-12-09)
- **Target Workspaces:** `backend-rs/` (`pg-domain-auth`, `pg-domain-gov`, `pg-gov-exec`, `core-rs`, `admin-edge`, `db/migrations`), `packages/ui` (`@pg/ui`), `admin-front/`, `merchant-front/`, `tests/`
- **Reference Inspiration:** `~/saraf/currencyExchange/` (`front-manager` role & authority picker architecture)
- **Canonical Destinations:** `project-design/parts/03-admin-front/00-ui-system.md`, `project-design/parts/03-admin-front/01-route-and-page-catalog.md`, `project-design/parts/01-core-back/04-governance-compliance.md`

---

## 1. Executive Summary & Reference Study (`~/saraf/`)

### 1.1 Reference Artifacts Studied

The following files in `~/saraf/currencyExchange/` define the reference Role Management and Authority Picker UX:

| File | Responsibility in Reference System |
| :--- | :--- |
| `front-manager/src/components/AuthoritiesPicker/index.tsx` | Visual grouped authority card picker with search, expand/collapse groups, group select/clear chips, 250 px CSS grid of clickable authority cards, and removable chip summary tray |
| `front-manager/src/pages/user/core/users/roles/index.tsx` | Dedicated Roles management CRUD screen (`Roles List`, `AddDialog`, `EditDialog`, inline role-name edit, delete confirmation) |
| `front-manager/src/pages/user/core/users/roles/authorities/index.ts` | Authoritative frontend catalogue of authority keys, human titles, and plain-language descriptions |
| `front-manager/src/pages/user/core/users/index.tsx` | Users list with multi-role assignment action (`Assign Roles` multi-select autocomplete) |
| `back/api/app/core/user/index.ts` | Backend `UserRole`, `UserRoleAuthority`, and `RoleToUserRelations` CRUD endpoints |

### 1.2 Core Design Intent Preserved from Saraf

1. **Zero raw permission strings in text inputs.** Operators never memorize or type comma-separated keys (`user:read, merchant:read`) into a `<textarea>` or `<input type="text">`.
2. **Clear functional domain groups.** Authorities are organized into logical, icon-badged, color-accented category cards (`border-inline-start`), each showing a live `selected / total` counter, a one-click group toggle chip (`All` / count), and smooth expand/collapse disclosure.
3. **Clickable, descriptive authority cards.** Inside each expanded group, authorities render in a responsive CSS grid (`repeat(auto-fill, minmax(260px, 1fr))`) where every card presents a clear human-readable title and a plain-language description of what the permission allows.
4. **Instant search & live summary tray.** Typing in the search bar filters across titles and descriptions and automatically hides groups with zero matches. A bottom summary card shows total selected count and domain-colored removable chips so an administrator can review and remove selections at a glance.
5. **First-class Roles CRUD + multi-role assignment.** Roles are managed as named, reusable bundles of authorities on a dedicated Roles workspace and assigned to users as composable roles.

### 1.3 Saraf Gaps Identified & How This Plan Extends the Design

| Dimension | Limitation Observed in `~/saraf/` | Payment Gateway Extension & Improvement |
| :--- | :--- | :--- |
| **Visual System & Dark/RTL Support** | Hardcoded hex colors (`#2196F3`, `#FF6B6B`), `borderLeft` (breaks Arabic RTL), raw `rgba(0,0,0,0.12)` borders, `transform: scale(1.02)` hover | 100% `@pg/ui` Vue 3.6 Vapor primitives, semantic `--pg-*` & `--pg-cat-*` light/dark tokens, logical `border-inline-start`, 1 px hairline borders, zero scale distortion |
| **Description Legibility** | Truncated inline descriptions via `clip(t(authority.description), 33)` (cuts off after ~5 words), forcing hover to read | Full 2–3 line wrapped description visible inline on every card, plus an optional hover/focus info popover listing unlocked portal routes, risk level, and technical key |
| **Search & Filtering Ergonomics** | Searching did not auto-expand matching groups; no quick filter pills or expand/collapse all | Searching auto-expands matching groups; toolbar includes `Expand all` / `Collapse all`, filter pills (`All`, `Selected / Effective`, `From Roles`, `Direct Overrides`, `Read-only`, `Write & Sensitive`, `Changed`), and an optional `Show technical keys` toggle |
| **Card Affordances** | No checkbox/checkmark glyph inside each authority card; no access-level or risk indicator | Explicit tactile checkbox/state icon (Checked / Inherited Link / Denied Slash / Escalation Lock), `Read` / `Write` / `Approve` / `Sensitive` pill, and `+ Added` / `− Removed` diff badges during editing |
| **User Direct Authority Assignment** | Saraf only allowed multi-role assignment (`Assign Roles`); no visual direct per-user grant/deny interface | **Unified Three-State User Authority Matrix**: reuses the exact same `PgAuthorityMatrix` component in `"user"` mode to display **Inherited from Role(s)**, **Direct Grant (+)**, and **Direct Deny Override (−)** side-by-side in one cohesive interface |
| **Governance & Maker-Checker** | Direct immediate DB writes with no approval workflow, no optimistic concurrency, no blast-radius preview | Full **four-eyes maker-checker** (`ApprovalSubjectType::AccessRole` & `USER`), optimistic `baseVersion` conflict protection, blast-radius count (`Affects N active users`), human-readable `<PgAuthorityDiff />` in the Approvals drawer, and immediate session invalidation on authority narrowing |
| **Privilege Safety & Compliance** | No closed server validation on user grants, no anti-escalation lock in UI, no Segregation-of-Duties (SoD) checks | Closed canonical `ADMIN_AUTHORITY_CATALOGUE` enforced by `core-rs`, `assert_grantable_authorities` locks unheld keys in the UI with `mdi-lock-outline`, and live **SoD conflict warnings** |
| **Enterprise Ops Tooling** | No role templates, side-by-side comparison, reverse lookup, or audit export | **Start-from-Template / Duplicate**, **Side-by-Side Role Comparison Drawer** (with "Differences only"), **Reverse Authority Lookup ("Who holds this?")**, and **XLSX Access Matrix Export** |

---

## 2. As-Built Diagnosis in Payment Gateway

Code inspection of the current Payment Gateway monorepo reveals five concrete gaps across database, backend, and frontend:

1. **Fixed Role Enum & No Custom Roles in Schema (`backend-rs/db/migrations/20261103000000_postgres18_init/migration.sql`):**
   - `users.role` is a PostgreSQL enum `"UserRole"` (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`, `MERCHANT_ADMIN`, `MERCHANT_STAFF`, `MERCHANT_CASHIER`) and `users.authorities_map` is a raw `JSONB` column.
   - There are no `access_roles`, `access_role_authorities`, or `user_access_roles` tables, and no `/roles` API routes.

2. **Open / Unvalidated Admin Authority Strings vs. Closed Merchant Catalogue:**
   - `backend-rs/crates/pg-domain-auth/src/authorities.rs` enforces a closed 17-authority `MERCHANT_AUTHORITY_CATALOGUE`.
   - By contrast, admin staff authorities have **no closed catalogue** in `pg-domain-auth`. `backend-rs/bins/core-rs/src/cli/admin.rs::admin_all_authorities()` enumerates 50+ keys, while `backend-rs/bins/core-rs/src/routes/admin_writes/users.rs` accepts arbitrary string arrays (`string_array(map, "authoritiesMap", 60, &mut issues)`).

3. **Plain Text Inputs in Admin UI (`admin-front`):**
   - `admin-front/src/components/users/UserAccessFields.tsx` (used in both `/users` quick-inspect and `/users/[id]`) renders a raw `<PgTextarea placeholder="user:read, user:write, merchant:read" />` with hint `"Comma-separated keys. Any role or authority change waits for a checker."` and a single-select `ADMIN_ROLES` dropdown.
   - `admin-front/src/pages/users/index.tsx` Invite User modal renders `<PgTextField placeholder="user:read, merchant:read" />`.
   - `admin-front/src/pages/users/[id].tsx` displays assigned authorities as an ungrouped list of raw string `MetaPill` chips (`key` strings with no titles, grouping, or descriptions).

4. **Dead & Drifted Legacy `AuthoritiesPicker` Files:**
   - `admin-front/src/features/AuthoritiesPicker/index.tsx` and `merchant-front/src/features/AuthoritiesPicker/index.tsx` exist in the repo as unimported dead code left over from an earlier Saraf port.
   - `admin-front/src/features/AuthoritiesPicker/index.tsx` breaks `@pg/ui` governance and styling: it passes `"primary"` to hex interpolation (`${group.color}15` → `"primary15"` invalid CSS), uses inline `<style scoped>` and `clip(..., 33)`, and reads `ADMIN_AUTHORITY_GROUPS` from `admin-front/src/utils/authorities.ts`, which lists outdated dot-notation UI keys (`joinrequests.review`, `users_admin.propose`) instead of the canonical colon-notation backend authorities enforced by `core-rs`.

5. **Domain Checker Coupling to `UserRole` (`pg-domain-gov` & `admin-front/src/layouts/sections.tsx`):**
   - `backend-rs/crates/pg-domain-gov/src/subject.rs::ApprovalSubjectType::domain_checker_roles()` checks `Role` (`UserRole` enum) for domain checker eligibility (e.g. `User` → `SecurityAdmin`, `AmlCase` → `Mlro`, `Adjustment` → `Finance`).
   - `admin-front/src/layouts/sections.tsx` checks `routesRoles` (`COMPLIANCE`/`MLRO` for AML routes, `SECURITY_ADMIN` for `AdminAcademyTeam`), and `core-rs/src/auth.rs` carries `user.role` in `Principal` and session JWTs.
   - **Design constraint:** Any new Role Management system **must preserve `users.role` (`UserRole` enum) as the user's Governance Track** so four-eyes domain checker separation and `sandbox_mirror` continue working seamlessly without regression.

---

## 3. Target Domain & Security Architecture

### 3.1 Two-Layer Role & Effective Authority Model

To support full dynamic Role Management and visual Direct Authority Assignment **without** breaking hot-path authentication or domain-checker enforcement, the system introduces a clean two-layer architecture:

```mermaid
flowchart LR
    U["User Row (users)<br/>• Governance Track: users.role (UserRole enum)<br/>• Direct Grants: direct_authorities (JSONB)<br/>• Direct Denies: denied_authorities (JSONB)"]
    UAR["user_access_roles<br/>(M:N assignment)"]
    AR["access_roles<br/>• 7 Seeded System Roles<br/>• N Custom Roles"]
    ARA["access_role_authorities<br/>(Closed Catalogue Keys)"]
    MAT["Transactional Materializer<br/>(core-rs / pg-gov-exec)"]
    MAP["users.authorities_map (JSONB)<br/>Materialized Effective Authorities"]
    AUTH["Hot-path Session & Authz<br/>resolve_session() -> Principal<br/>ADMIN_UI_PROJECTION -> Portal UI"]

    U --> UAR
    UAR --> AR
    AR --> ARA
    ARA --> MAT
    U --> MAT
    MAT --> MAP
    MAP --> AUTH
```

1. **Governance Track (`users.role`, `"UserRole"` enum — preserved):**
   - Represents the staff member's institutional governance track (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`).
   - Continues to govern `ApprovalSubjectType::domain_checker_roles()`, `routesRoles`, AML confidentiality track, and Academy team supervision.
2. **Composable Access Roles (`access_roles` + `access_role_authorities` + `user_access_roles`):**
   - **7 Seeded System Roles** (`is_system = true`, `slug` matching the 7 staff `UserRole` enum values, pre-populated from `cli/admin.rs::role_authorities()`). System roles cannot be deleted and their `slug` is immutable, though their authorities can still be reviewed and edited under maker-checker governance.
   - **Unlimited Custom Roles** (`is_system = false`), each with `name`, `slug`, `description`, optional `governance_track` hint (auto-suggested when assigning the role to a new user), `default_is_maker` / `default_is_checker` hints, `status` (`ACTIVE` | `ARCHIVED`), and optimistic `version`.
   - **Many-to-Many User Assignment:** A staff user may hold 0, 1, or multiple `ACTIVE` Access Roles simultaneously (e.g., `KYB Reviewer` + `Report Runner`).
3. **Three-State User Direct Authority Assignment:**
   - `users.direct_authorities` (`JSONB` array): explicit direct authority grants added on top of the user's assigned roles.
   - `users.denied_authorities` (`JSONB` array): explicit direct deny overrides that subtract specific authorities even if granted by an assigned role (for least-privilege exceptions without cloning a whole role).
   - **Effective Authority Resolution Formula (authoritative in `core-rs`):**
     $$\text{Effective}(u) = \Big(\bigcup_{r \in \text{ActiveRoles}(u)} \text{Authorities}(r)\Big) \cup \text{DirectGrants}(u) \setminus \text{DirectDenies}(u)$$
   - Invariant: `direct_authorities` and `denied_authorities` must be disjoint (the API rejects overlap and the UI toggles cleanly between states).
4. **Transactional Materialization into `users.authorities_map`:**
   - Every time a user's roles, `direct_authorities`, or `denied_authorities` change—or an `access_role`'s authorities or `status` changes (on approval execution)—`core-rs` / `pg-gov-exec` recomputes `Effective(u)` and writes the sorted array into `users.authorities_map` **within the same database transaction**.
   - **Zero hot-path penalty:** `core-rs/src/auth.rs::resolve_session` continues to read `user.authorities_map` with a single primary-key lookup and zero extra joins.
   - **Immediate revocation enforcement:** Whenever recomputation removes at least one authority from `Effective(u)` (or disables/archives a role), `core-rs` / `pg-gov-exec` sets `users.sessions_invalid_before = now()` for all affected users in the same transaction, forcing active sessions with removed permissions to re-authenticate immediately.

### 3.2 Canonical Closed Admin Authority Catalogue

Move the admin authority vocabulary out of ad-hoc lists into a single closed Rust source of truth at `backend-rs/crates/pg-domain-auth/src/admin_authorities.rs` (mirroring `authorities.rs` for merchants). Every authority key, group, access level, sensitivity flag, and UI projection lives here and is served dynamically to `admin-front` via `GET /roles/authority-catalog` (with localized EN/AR labels in `admin-front/src/constants/i18n/roles.ts` keyed by `authorityKey` and `groupId`).

**Total Canonical Keys:** `53` backend authorities (`50` existing operational/governance keys from `cli/admin.rs::admin_all_authorities()` + `3` new RBAC keys `role:read`, `role:write`, `role:assign`) across **10 Functional Domain Groups**:

| # | Group ID & Title | MDI Icon | Token | Authority Keys | Access / Sensitivity Notes |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `onboarding` — **Onboarding & Merchants** | `mdi-storefront-outline` | `--pg-cat-onboarding` | `merchant:read`, `merchant:write`, `kyb:read`, `kyb:write` | `merchant:write` & `kyb:write` trigger maker-checker proposals for sensitive merchant/KYB decisions |
| 2 | `operations` — **Payments & Operations** | `mdi-swap-horizontal-circle-outline` | `--pg-cat-operations` | `attempt:read`, `attempt:inquire`, `case:read`, `case:write`, `operator:read`, `operator:write`, `dispute:read`, `dispute:write` | Transaction monitoring, rail inquiry, operator cases, dispute intake |
| 3 | `finance` — **Finance & Settlement** | `mdi-cash-multiple` | `--pg-cat-finance` | `finance:read`, `finance:write`, `cashout:read`, `cashout:review`, `commission:read`, `commission:write`, `velocity:read`, `velocity:write`, `reconciliation:read`, `reconciliation:write` | Adjustments, cash-out processing, pricing/velocity proposals, reconciliation resolution |
| 4 | `compliance` — **Compliance & AML** | `mdi-scale-balance` | `--pg-cat-compliance` | `compliance:read`, `compliance:write`, `aml:read`, `aml:write`, `aml:review`, `aml:release`, `aml.read_confidential` | `aml.read_confidential` & `aml:release` are **SENSITIVE / CONFIDENTIAL**; pair with `COMPLIANCE`/`MLRO` track for AML screens |
| 5 | `reporting` — **Reporting & Studio** | `mdi-file-chart-outline` | `--pg-cat-reporting` | `report:review`, `report:approve`, `report_engine:run`, `report_engine:author` | `report_engine:author` unlocks Report Studio & Chrome; `report:approve` authorizes regulatory filing |
| 6 | `gateways` — **Gateways & Credentials** | `mdi-connection` | `--pg-cat-gateways` | `gateway:read`, `gateway:write`, `gateway:test`, `credential:read`, `credential:write` | Gateway configuration, rail testing, encrypted credential sets |
| 7 | `governance` — **Approvals & Governance** | `mdi-clipboard-check-outline` | `--pg-cat-governance` | `approval:read`, `approval:check`, `approval:write` | Viewing the four-eyes queue and acting as maker/checker (`approval:check` is **APPROVE**) |
| 8 | `identity` — **Users & Role Management** | `mdi-shield-account-outline` | `--pg-cat-identity` | `user:read`, `user:write`, `role:read`, `role:write`, `role:assign` | Staff user inspection/invites (`user:*`), custom role definitions (`role:read`/`write`), and role assignments (`role:assign`) |
| 9 | `security` — **Security & Storage Vault** | `mdi-shield-lock-outline` | `--pg-cat-security` | `security:read`, `security:write`, `system:storage:read`, `system:storage:admin`, `system:storage:legal-hold` | Backups, restore drills, audit log, object storage, and **LEGAL HOLD** (`system:storage:legal-hold`) |
| 10 | `settings` — **Platform Settings & Wildcard** | `mdi-cog-outline` | `--pg-cat-settings` | `settings:read`, `settings:write`, `*` | Platform configuration & checkout help; `*` (**Super-Admin Wildcard**) is isolated in a dedicated caution section and grantable only by `*` holders |

#### Complete Authority Catalogue Metadata Schema (Per Key)

Every entry in `ADMIN_AUTHORITY_CATALOGUE` declares:
- `key`: canonical backend string (e.g. `"finance:write"`)
- `group`: group ID (`"finance"`)
- `title`: concise human title (`"Propose Finance Adjustments"`)
- `description`: clear 1–2 sentence operator-facing description (`"Allows proposing ledger adjustments, refunds, and chargeback corrections for checker approval."`)
- `level`: `"READ" | "WRITE" | "APPROVE" | "ADMIN"`
- `sensitive`: `boolean` (highlights high-impact/confidential/privileged permissions)
- `makerChecker`: `boolean` (indicates actions guarded by four-eyes approval)
- `uiScreens`: list of unlocked admin routes/surfaces (e.g., `["Adjustments"]`) for hover/detail inspection

#### Backward Compatibility for Existing `SECURITY_ADMIN` Users

Route policies for the new `/roles/**` endpoints accept:
- Reads (`GET /roles`, `GET /roles/:id`, `GET /authorities/:key/holders`): `["role:read", "security:read", "user:read"]`
- Role definition writes (`POST /roles`, `PATCH /roles/:id`, `DELETE /roles/:id`): `["role:write", "security:write"]`
- Role assignment (`PATCH /users/:id` with `roleIds`): `["role:assign", "user:write", "security:write"]`

And `ADMIN_UI_PROJECTION` in `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs` adds projections for `role:read`, `role:write`, `role:assign` (and projects `security:read` → `roles.read`, `security:write` → `roles.read`, `roles.write`, `roles.assign`) so existing seeded `SECURITY_ADMIN` accounts have immediate access without re-seeding.

### 3.3 Maker-Checker Governance, Anti-Escalation & Segregation of Duties (SoD)

1. **New Approval Subject (`ApprovalSubjectType::AccessRole`):**
   - Added to `backend-rs/crates/pg-domain-gov/src/subject.rs` as `"ACCESS_ROLE"` under `ApprovalDomain::Security`.
   - `domain_checker_roles()` → `Some(&[Role::SecurityAdmin])` (consistent with `ApprovalSubjectType::User`).
   - Single-open-approval guard mirrors `USER`: only one `PENDING_REVIEW` / `DRAFT` / `APPROVED` `ACCESS_ROLE` request may exist per `role_id` at a time (`409 APPROVAL_ALREADY_PENDING`).

2. **Governance Rules Matrix:**

| Action | Path / Subject | Governance Mode | Guards Enforced by `core-rs` |
| :--- | :--- | :--- | :--- |
| **Create Custom Role** | `POST /roles` (`ACCESS_ROLE`) | Maker-Checker (`202`) | Closed catalogue check; `assert_grantable_authorities`; unique `name` & `slug`; mandatory checklist |
| **Update Role (Metadata / Authorities)** | `PATCH /roles/:id` (`ACCESS_ROLE`) | Maker-Checker (`202`) | `baseVersion` optimistic lock (`409 ROLE_VERSION_CONFLICT`); `assert_grantable_authorities`; records `affectedUserCount` in `payload_diff_json`; recomputes `users.authorities_map` + bumps `sessions_invalid_before` if narrowed on approval execution |
| **Archive / Delete Custom Role** | `POST /roles/:id/archive` or `DELETE /roles/:id` (`ACCESS_ROLE`) | Maker-Checker (`202`) | `is_system = true` blocked (`403 SYSTEM_ROLE_IMMUTABLE`); `DELETE` blocked if `user_access_roles` count > 0 (`409 ROLE_IN_USE`) |
| **Assign Roles / Direct Grant to User** | `PATCH /users/:id` (`USER`) | Maker-Checker (`202`) | `user_state_version` optimistic lock; `assert_grantable_authorities` against effective authorities; `SELF_MODIFICATION_FORBIDDEN` if `id == actor` |
| **Direct Deny / Role Removal Only (Narrowing)** | `PATCH /users/:id` (`USER`) | Immediate (`200`) or Maker-Checker per policy | Mirrors existing restrictive-change fast-path (`status = SUSPENDED/DISABLED` and `mfaRequired = true` apply immediately); audited + bumps `sessions_invalid_before = now()` |
| **Self-Modification** | Any `USER` write on own account | Forbidden (`403`) | `SELF_MODIFICATION_FORBIDDEN` |
| **Privilege Escalation** | Any role or user write | Forbidden (`403`) | `AUTHORITY_ESCALATION_FORBIDDEN` if requesting any key not held by the maker (`*` requires `*`) |

3. **Advisory Segregation-of-Duties (SoD) Rules Engine:**
   Evaluated deterministically in `pg-domain-auth` (for backend approval metadata) and mirrored in `PgAuthorityMatrix` (for real-time UI warnings):
   - **`SOD_FINANCE_MAKER_CHECKER`**: Holds both `finance:write` (or `commission:write` / `reconciliation:write`) AND `approval:check` — risk of self-approving financial adjustments or pricing.
   - **`SOD_AML_INVESTIGATOR_MLRO`**: Holds both `aml:write` AND `aml:release` (or `report:approve`) — risk of unreviewed AML case release or regulatory filing.
   - **`SOD_SECURITY_LEGAL_HOLD`**: Holds both `security:write` AND `system:storage:legal-hold` — broad security + legal evidence retention overlap.
   - **`SOD_WILDCARD_GRANT`**: Holds `*` — bypasses granular least-privilege scoping; recommend explicit domain roles instead.

---

## 4. Database Schema & Migration Design

Create a new migration in `backend-rs/db/migrations/` (e.g., `20261210000000_access_roles_and_direct_authorities/migration.sql`) compliant with `core-rs migrate lint` and `core-rs schema check-sql-objects --strict`.

### 4.1 SQL DDL Specification

```sql
-- 1. First-class Access Roles table
CREATE TABLE "access_roles" (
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

CREATE UNIQUE INDEX "access_roles_slug_key" ON "access_roles" ("slug");
CREATE UNIQUE INDEX "access_roles_name_lower_key" ON "access_roles" (LOWER("name"));
CREATE INDEX "access_roles_status_system_idx" ON "access_roles" ("status", "is_system");

-- 2. Role -> Authorities mapping (normalized for fast reverse lookup & joins)
CREATE TABLE "access_role_authorities" (
    "role_id"       UUID         NOT NULL,
    "authority_key" TEXT         NOT NULL,
    "created_at"    TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "access_role_authorities_pkey" PRIMARY KEY ("role_id", "authority_key"),
    CONSTRAINT "access_role_authorities_role_id_fkey"
        FOREIGN KEY ("role_id") REFERENCES "access_roles" ("id")
        ON DELETE CASCADE ON UPDATE CASCADE
);

CREATE INDEX "access_role_authorities_authority_key_idx"
    ON "access_role_authorities" ("authority_key", "role_id");

-- 3. User <-> Access Role M:N join table
CREATE TABLE "user_access_roles" (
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

CREATE INDEX "user_access_roles_role_id_idx" ON "user_access_roles" ("role_id");

-- 4. Explicit Direct Authority Overrides on users (additive grants & subtractive denies)
ALTER TABLE "users"
    ADD COLUMN IF NOT EXISTS "direct_authorities" JSONB NOT NULL DEFAULT '[]'::jsonb,
    ADD COLUMN IF NOT EXISTS "denied_authorities" JSONB NOT NULL DEFAULT '[]'::jsonb;

-- 5. Single open approval guard for ACCESS_ROLE (mirrors USER partial unique index)
CREATE UNIQUE INDEX IF NOT EXISTS "approval_requests_single_open_access_role_idx"
    ON "approval_requests" ("subject_type", "subject_id")
    WHERE "subject_type" = 'ACCESS_ROLE'
      AND "state" IN ('PENDING_REVIEW', 'DRAFT', 'APPROVED');
```

### 4.2 Lossless Online Seed & Backfill Strategy

Inside the same migration (plus idempotent seed helper in `core-rs/src/cli/admin.rs` / `seed/`):
1. Seed the **7 System Roles** with deterministic UUIDv5/v7 IDs and `is_system = true`:
   - `gateway_admin` (`GATEWAY_ADMIN`), `security_admin` (`SECURITY_ADMIN`), `finance` (`FINANCE`), `operator` (`OPERATOR`), `compliance` (`COMPLIANCE`), `mlro` (`MLRO`), `support` (`SUPPORT`).
   - Populate `access_role_authorities` for each system role from the canonical baseline in `cli/admin.rs::role_authorities()`.
2. For every existing staff user (`merchant_id IS NULL`):
   - Insert `(user.id, system_role_id)` into `user_access_roles` matching their current `users.role`.
   - Compare their existing `users.authorities_map` against the system role's baseline authorities:
     - Keys present in `users.authorities_map` that are **not** in the system role → written to `users.direct_authorities`.
     - Keys present in the system role that are **absent** from `users.authorities_map` → written to `users.denied_authorities`.
   - **Result:** Recomputing `Effective(u)` produces the **exact byte-equivalent set of authorities** every existing user already holds — zero privilege loss and zero privilege escalation during upgrade.
3. Update `pg_gov_exec::commerce::user_state_version(...)` to include sorted `assigned_role_ids`, `direct_authorities`, and `denied_authorities` alongside `role`, `status`, `authorities_map`, `is_maker`, `is_checker`, `mfa_required`.

---

## 5. Backend API Contracts (`core-rs` & `admin-edge`)

All admin endpoints mount under `core-rs` (`/internal/admin/...`) and are proxied/validated by `admin-edge` (`/admin/...`). `admin-edge` remains stateless and never receives database or KMS secrets.

### 5.1 Role Management & Authority Discovery Endpoints

| Method & Path (Edge) | Core Route | Required Authorities | Policy / Governance | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `GET /admin/roles/authority-catalog` | `GET /internal/admin/roles/authority-catalog` | `role:read`, `security:read`, `user:read`, `user:write` | Session + MFA | Returns grouped canonical `ADMIN_AUTHORITY_CATALOGUE`, SoD rule definitions, and `grantableKeys` for the caller |
| `GET /admin/roles` | `GET /internal/admin/roles` | `role:read`, `security:read`, `user:read` | Session + MFA | Paginated/filtered list (`search`, `status`, `isSystem`, `hasAuthority`, `governanceTrack`) with counts & `pendingApprovalId` |
| `GET /admin/roles/summary` | `GET /internal/admin/roles/summary` | `role:read`, `security:read`, `user:read` | Session + MFA | KPI strip metrics (`total`, `system`, `custom`, `active`, `archived`, `usersWithDirectOverrides`, `pendingApprovals`) |
| `GET /admin/roles/export` | `GET /internal/admin/roles/export` | `role:read`, `security:read` | Session + MFA + checklist | Full role-by-authority matrix rows for XLSX export |
| `GET /admin/roles/:id` | `GET /internal/admin/roles/:id` | `role:read`, `security:read`, `user:read` | Session + MFA | Role details, `version`, `authorities[]`, `assignedUsers[]` (sample + total), `pendingApproval`, `auditTrail[]`, `sodWarnings[]` |
| `POST /admin/roles` | `POST /internal/admin/roles` | `role:write`, `security:write` | Maker-Checker (`ACCESS_ROLE`) → `202` | Propose new custom role (with `name`, `slug`, `description`, `governanceTrack`, `defaultIsMaker`, `defaultIsChecker`, `authorities[]`, `reason`, `checklist`) |
| `PATCH /admin/roles/:id` | `PATCH /internal/admin/roles/:id` | `role:write`, `security:write` | Maker-Checker (`ACCESS_ROLE`) → `202` | Propose role update (`baseVersion`, changed fields, `authorities[]`, `reason`, `checklist`); enforces `409 ROLE_VERSION_CONFLICT` |
| `POST /admin/roles/:id/archive` | `POST /internal/admin/roles/:id/archive` | `role:write`, `security:write` | Maker-Checker (`ACCESS_ROLE`) → `202` | Archive/unarchive custom role (`403 SYSTEM_ROLE_IMMUTABLE` on system roles) |
| `DELETE /admin/roles/:id` | `DELETE /internal/admin/roles/:id` | `role:write`, `security:write` | Maker-Checker (`ACCESS_ROLE`) → `202` | Delete unused custom role (`409 ROLE_IN_USE` if assigned to >= 1 user; `403 SYSTEM_ROLE_IMMUTABLE` on system roles) |
| `GET /admin/authorities/:key/holders` | `GET /internal/admin/authorities/:key/holders` | `role:read`, `security:read`, `user:read` | Session + MFA | Reverse lookup: all roles holding `:key` + all active users holding `:key` annotated with `viaRoles[]` and `isDirect` |

### 5.2 Extended Staff User Endpoints (Backward-Compatible)

- **`GET /admin/users` & `GET /admin/users/:id`:**
  Keep all existing fields (`role`, `authoritiesMap`, `version`, `capabilities`, etc.) and add:
  ```json
  {
    "assignedRoles": [
      { "id": "019...", "slug": "finance", "name": "Finance Officer", "isSystem": true, "status": "ACTIVE", "authorityCount": 16 }
    ],
    "directAuthorities": ["report_engine:author"],
    "deniedAuthorities": ["velocity:write"],
    "effectiveAuthorities": ["finance:read", "finance:write", "..."],
    "authorityProvenance": {
      "finance:read": { "state": "INHERITED", "roles": ["Finance Officer"] },
      "report_engine:author": { "state": "DIRECT_GRANT", "roles": [] },
      "velocity:write": { "state": "DIRECT_DENY", "roles": ["Finance Officer"] }
    },
    "sodWarnings": [
      { "code": "SOD_FINANCE_MAKER_CHECKER", "severity": "warning", "authorities": ["finance:write", "approval:check"] }
    ]
  }
  ```
- **`POST /admin/users` (Invite) & `PATCH /admin/users/:id`:**
  - Accept `roleIds?: string[]`, `directAuthorities?: string[]`, `deniedAuthorities?: string[]` alongside existing `role`, `status`, `isMaker`, `isChecker`, `mfaRequired`, `baseVersion`, `reason`, `checklist`.
  - Retain legacy `authorities` field in `admin-edge` (`contract.rs::to_core_user_update`) for one release window so existing API consumers/tests continue passing, while new UI payloads send `roleIds`, `directAuthorities`, and `deniedAuthorities` explicitly.
- **`GET /internal/admin/users/:id` & `capabilities`:**
  Extend `staff_capabilities()` with `assignRoles: has(&["role:assign", "user:write", "security:write"])` and `manageRoles: has(&["role:write", "security:write"])`.

### 5.3 `admin-edge` Contract & Schema Changes

- `backend-rs/bins/admin-edge/src/routes.rs`: mount the 10 role/authority routes with `Guard::Authorities(&["role:read", "security:read", "user:read"])` (reads) and `Guard::Authorities(&["role:write", "security:write"])` (writes).
- `backend-rs/bins/admin-edge/src/schemas.rs`: strict Zod-equivalent schema builders (`role_create()`, `role_patch()`, `role_archive()`, `authority_key_params()`, plus extended `user_create()` / `user_patch()`).
- `backend-rs/bins/admin-edge/src/contract.rs`: pure translation mappers `to_core_role_create`, `to_core_role_patch`, and updated `to_core_user_create` / `to_core_user_update`.

---

## 6. `@pg/ui` Shared Component Architecture (Vue 3.6 Vapor)

All UI primitives live exclusively in `packages/ui/src/` to comply with the `@pg/ui` Single-Source-of-Truth governance policy (`bun run ui:audit`). Dead legacy files `admin-front/src/features/AuthoritiesPicker/index.tsx` and `merchant-front/src/features/AuthoritiesPicker/index.tsx` will be deleted.

### 6.1 Domain Category Design Tokens (`packages/ui/src/tokens/fintech-2026.css`)

Add 10 WCAG AA+ domain accent tokens for both `:root` (light) and `[data-theme="dark"]` / `.v-theme--dark` (dark):

| Token | Light Ink / Border | Soft Background (Light) | Soft Background (Dark) |
| :--- | :--- | :--- | :--- |
| `--pg-cat-onboarding` | `#0284c7` | `rgba(2, 132, 199, 0.08)` | `rgba(56, 189, 248, 0.14)` |
| `--pg-cat-operations` | `#4f46e5` | `rgba(79, 70, 229, 0.08)` | `rgba(129, 140, 248, 0.14)` |
| `--pg-cat-finance` | `#059669` | `rgba(5, 150, 105, 0.08)` | `rgba(52, 211, 153, 0.14)` |
| `--pg-cat-compliance` | `#d97706` | `rgba(217, 119, 6, 0.09)` | `rgba(251, 191, 36, 0.14)` |
| `--pg-cat-reporting` | `#7c3aed` | `rgba(124, 58, 237, 0.08)` | `rgba(167, 139, 250, 0.14)` |
| `--pg-cat-gateways` | `#0d9488` | `rgba(13, 148, 136, 0.08)` | `rgba(45, 212, 191, 0.14)` |
| `--pg-cat-governance` | `#2563eb` | `rgba(37, 99, 235, 0.08)` | `rgba(96, 165, 250, 0.14)` |
| `--pg-cat-identity` | `#9333ea` | `rgba(147, 51, 234, 0.08)` | `rgba(192, 132, 252, 0.14)` |
| `--pg-cat-security` | `#dc2626` | `rgba(220, 38, 38, 0.08)` | `rgba(248, 113, 113, 0.14)` |
| `--pg-cat-settings` | `#475569` | `rgba(71, 85, 105, 0.08)` | `rgba(148, 163, 184, 0.14)` |

### 6.2 `PgAuthorityMatrix` Component (`packages/ui/src/inputs/PgAuthorityMatrix.tsx`)

`PgAuthorityMatrix` serves both **Role Management** (`mode="role"`) and **User Direct Authority Assignment** (`mode="user"`), and works identically for Admin (53 keys) and Merchant (17 keys) catalogues.

#### TypeScript Contract

```ts
export type PgAuthorityLevel = "READ" | "WRITE" | "APPROVE" | "ADMIN";

export type PgAuthorityItem = {
    key: string;
    title: string;
    description: string;
    level: PgAuthorityLevel;
    sensitive?: boolean;
    makerChecker?: boolean;
    uiScreens?: string[];
};

export type PgAuthorityGroup = {
    id: string;
    title: string;
    description?: string;
    icon: string;
    accentToken: string; // e.g. "--pg-cat-finance"
    authorities: PgAuthorityItem[];
};

export type PgAuthoritySource = {
    roleId: string;
    roleName: string;
};

export type PgSodWarning = {
    code: string;
    severity: "warning" | "danger";
    title: string;
    description: string;
    authorities: string[];
};

export type PgAuthorityMatrixProps = {
    catalog: PgAuthorityGroup[];
    mode: "role" | "user";
    /** In "role" mode: all granted keys. In "user" mode: explicit direct grants. */
    modelValue: string[];
    /** In "user" mode: keys inherited from assigned AccessRoles. */
    inherited?: Record<string, PgAuthoritySource[]>;
    /** In "user" mode: keys explicitly denied despite role inheritance. */
    denied?: string[];
    /** Original values prior to editing, enabling live "+ Added" / "− Removed" badges. */
    baseline?: string[];
    baselineDenied?: string[];
    /** Keys the current operator holds and may grant (others render locked). */
    grantableKeys?: string[];
    sodWarnings?: PgSodWarning[];
    disabled?: boolean;
    readonly?: boolean;
    density?: "comfortable" | "compact";
    showTechnicalKeys?: boolean;
};
```

#### Visual Layout Wireframe

```text
+--------------------------------------------------------------------------------------+
| [ 🔍 Search by permission name, description, screen, or key...               ] [✕]   |
| Filter: (All 53) (Effective 19) (From Roles 16) (Direct +4) (Denied −1) (Changed 3)  |
| Access: [All] [Read-only] [Write & Sensitive]   [Expand all] [Collapse all] [🔑 Keys]|
+--------------------------------------------------------------------------------------+
| ⚠ SoD Warning: Finance Write + Approval Check grants maker & checker on Finance.     |
+--------------------------------------------------------------------------------------+
| ▌ 🏦 Finance & Settlement                       10 / 10 active  [Read-only] [All] ⌃ |
|   Adjustments, cash-outs, pricing/velocity proposals, and ledger reconciliation      |
| +------------------------------------+ +------------------------------------+        |
| | [✓] Propose Adjustments   [Write]  | | [🔗] Read Liquidity       [Read]   |        |
| | Allows proposing refunds, charge-  | | View live liquidity pools, pending |        |
| | backs, and ledger corrections for  | | settlements, and solvency ratios.  |        |
| | four-eyes checker approval.        | |                                    |        |
| | + Direct Grant   finance:write ⓘ   | | From: Finance Officer  [Deny −] ⓘ  |        |
| +------------------------------------+ +------------------------------------+        |
| +------------------------------------+ +------------------------------------+        |
| | [⊘] Propose Velocity      [Write]  | | [🔒] Process Cash-Outs   [Approve] |        |
| | Modify velocity caps & rules.      | | Review and execute merchant payout |        |
| |                                    | | batches after approval checks.     |        |
| | Denied override (Finance) [Undo] ⓘ | | Requires holding cashout:review ⓘ  |        |
| +------------------------------------+ +------------------------------------+        |
+--------------------------------------------------------------------------------------+
| ▌ ⚖ Compliance & AML                            0 / 7 active    [Read-only] [All] ⌄ |
+--------------------------------------------------------------------------------------+
| Summary: Effective 19 / 53 (16 from 2 roles · +4 direct grants · −1 denied override) |
| Direct Grants: [Propose Adjustments ✕] [Author Reports ✕]   Denied: [Velocity ✕]     |
+--------------------------------------------------------------------------------------+
```

#### Three-State Interaction Semantics (`mode="user"`)

Each authority card resolves cleanly into one of four visual states:

1. **Unassigned** (not in any role, not in `direct`, not in `denied`):
   - Neutral hairline border (`--pg-border-subtle`). Clicking toggles **Direct Grant (+)**.
2. **Inherited from Role(s)** (in `inherited[key]`, not in `denied`):
   - Displays role provenance badge (`From: Finance Officer`) and muted link indicator (`mdi-link-variant`).
   - Includes an explicit action pill `[Deny −]` (or secondary action) rather than accidentally flipping on a casual click; clicking `[Deny −]` moves the key into `denied[]` (**Direct Deny Override**).
   - If the key is *also* in `direct[]`, displays `From: Finance + Direct` so removing the role later still preserves the direct grant if intended (with a one-click `"Remove redundant direct grant"` helper).
3. **Direct Grant (+)** (in `direct[]`, not in `inherited[key]`):
   - Accent domain border (`2px solid var(--pg-cat-<domain>)`) + soft category tint + `Direct Grant` pill. Clicking removes the direct grant.
4. **Direct Deny Override (−)** (in `denied[]` while `inherited[key]` exists):
   - Danger dashed border (`1px dashed var(--pg-status-danger-border)`) + `--pg-status-danger-bg` tint + strikethrough title + `Denied override` pill and `[Restore]` button.
5. **Escalation-Locked** (`grantableKeys` provided and `!grantableKeys.includes(key)`):
   - Reduced contrast + `mdi-lock-outline` badge; non-interactive for granting, with tooltip explaining `"You cannot grant an authority you do not hold."`

#### Keyboard & Accessibility Contract

- Every group header is a native `<button aria-expanded="true|false">`.
- Every authority card supports `role="checkbox"`, `aria-checked`, `aria-disabled`, `Tab`, `Space`, and `Enter` toggles.
- Searching automatically expands every matching group and announces result count via an `aria-live="polite"` region.

### 6.3 `PgAuthorityDiff` Component (`packages/ui/src/data/PgAuthorityDiff.tsx`)

A shared presentation component that translates raw authority changes into domain-grouped human cards for:
1. **Role Edit Submission Preview** (`/roles/:id`)
2. **User Access Edit Submission Preview** (`/users/:id` & `/users` drawer)
3. **Approvals Queue Inspector** (`admin-front/src/pages/approvals/index.tsx` & `approvalPresentation.ts`) for both `ACCESS_ROLE` and `USER` approvals.

Displays:
- **Blast Radius Banner** (for `ACCESS_ROLE`): `"Approving this change updates effective authorities for 14 active users."`
- **Assigned Roles Diff** (`+ Added Role: KYB Reviewer`, `− Removed Role: Support`)
- **Authority Changes Grouped by Domain**:
  - Green `+ Granted` chips with human title + description tooltip
  - Red `− Revoked / Denied` chips with human title
- **Governance & Track Changes** (`role`, `isMaker`, `isChecker`, `mfaRequired`, `status`)
- **Triggered SoD Warnings** highlighted inline for the checker before clicking Approve.

---

## 7. Admin Portal Pages, Navigation & User Flows

### 7.1 Navigation & Routing (`admin-front/src/`)

Add three routes under the **Governance** navigation section in `admin-front/src/layouts/sections.tsx`, `admin-front/src/router/index.ts`, and `admin-front/src/utils/routeAuthorities.ts`:

| Route Path | Route Name | Icon | UI Authority Gate | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `/roles` | `AdminRoles` | `mdi-shield-key-outline` | `role:read`, `role:write`, `security:read`, `security:write`, `user:read` | Roles directory, quick inspect, comparison drawer, reverse lookup, XLSX export |
| `/roles/new` | `AdminRoleCreate` | `mdi-shield-plus-outline` | `role:write`, `security:write` | Full-page custom role builder with template cloning & `PgAuthorityMatrix` |
| `/roles/:id` | `AdminRoleDetail` | `mdi-shield-edit-outline` | `role:read`, `role:write`, `security:read`, `security:write`, `user:read` | Role workspace with `Authorities & Details`, `Assigned Users`, and `Audit & Approvals` tabs |

### 7.2 Roles Directory Page (`admin-front/src/pages/roles/index.tsx`)

- **Header Actions:** `Refresh`, `Who holds authority?` (reverse lookup drawer), `Compare roles` (comparison drawer), `Export matrix (XLSX)`, primary `+ Create role`.
- **KPI `PgMetricStrip`:** Total Roles · System Roles · Custom Roles · Users with Direct Overrides · Pending Role Approvals.
- **`ApiTable` Columns:**
  1. `Role` (Name + monospace `slug` + short description)
  2. `Type` (`StatusBadge`: `System` neutral vs `Custom` info)
  3. `Governance Track` (`FINANCE`, `COMPLIANCE`, etc., or `Flexible`)
  4. `Authorities` (Total count + top 3 domain badges, e.g., `16 · Finance, Approvals, Reporting`)
  5. `Assigned Users` (Clickable count badge linking directly to `/users?roleId=<id>`)
  6. `Status` (`ACTIVE` / `ARCHIVED` + `Pending approval` badge if open `ACCESS_ROLE` request exists)
  7. `Updated` (Timestamp + version pill `v3`)
  8. `Actions` (`Inspect` drawer, `Edit role`, `Duplicate as template`, `Compare`, `Archive / Delete`)
- **Quick-Inspect Drawer (`PgDrawer` 760 px):** Opens on row click to show read-only grouped authority cards (`<PgAuthorityMatrix readonly />`), assigned users preview, and `"Edit in workspace"` CTA.
- **Role Comparison Drawer (`PgDrawer` 960 px):** Select 2–3 roles side by side; renders a domain-grouped matrix table with `✓` / `—` columns and a `"Show differences only"` switch.
- **Reverse Authority Lookup Drawer (`PgDrawer` 760 px):** Pick any authority from the 53-key catalogue to list every Role and every Active Staff User holding it (showing `Via: Finance Officer` vs `Direct Grant`).

### 7.3 Create / Edit Role Workspace (`admin-front/src/pages/roles/new.tsx` & `[id].tsx`)

Instead of a cramped modal (as in Saraf's `AddDialog`/`EditDialog`), editing 53 grouped authority cards uses a full-page workspace with a sticky save bar:

1. **Zone A — Role Profile & Governance Defaults (`SurfaceCard`):**
   - `Name`, `Slug` (auto-slugified on create, locked on system roles), `Description`.
   - `Default Governance Track` (`UserRole` autocomplete — optional hint when assigning this role during user invite).
   - `Default Maker / Checker Flags` (`defaultIsMaker`, `defaultIsChecker` switches).
   - **Template Loader (Create mode):** `"Start from existing role"` selector (e.g., clone `Operator` or `Finance` authorities as a starting point, then customize).
   - **Blast-Radius Alert (Edit mode):** `"This role is currently assigned to 12 active staff members. Authority changes require Security Admin checker approval and take effect immediately upon approval."`
2. **Zone B — Grouped Authority Matrix (`SurfaceCard`):**
   - Renders `<PgAuthorityMatrix mode="role" />` with live `+ Added` / `− Removed` badges against the loaded role version.
3. **Zone C — Change Review & Maker-Checker Submission (`SurfaceCard`):**
   - Renders `<PgAuthorityDiff />` showing exact added/removed authorities and any triggered SoD warnings.
   - Mandatory `Reason` field + `FormChecklist` (`ROLE_WRITE_CHECKS`: scope verified, least-privilege reviewed, SoD warnings reviewed, authority confirmed).
   - Submits `POST /admin/roles` or `PATCH /admin/roles/:id` with `baseVersion` → shows `202` confirmation banner with `"Open approval"` link.
4. **Workspace Tabs on `/roles/:id` (`PgSegmentedTabs`):**
   - `Authorities & Details` | `Assigned Users (N)` | `Audit & Approvals`

### 7.4 User Direct Authority Assignment Upgrade (`admin-front/src/pages/users/`)

Replaces all raw comma-separated authority text inputs across the Admin Users console:

1. **`admin-front/src/components/users/UserAccessFields.tsx` & `userAccess.ts`:**
   - **Assigned Roles (`PgAutocomplete` multiple + chips):** Select 0..N `access_roles` fetched from `/admin/roles`. Each selected chip displays the role name and authority count, with a quick `"View role"` popover.
   - **Primary Governance Track (`PgAutocomplete` of `ADMIN_ROLES`):** Clearly labeled `"Governance & Checker Track"` with hint explaining it determines domain checker eligibility (`FINANCE`, `MLRO`, `COMPLIANCE`, `SECURITY_ADMIN`, etc.) and AML confidentiality access. Auto-suggests from the first assigned role if unchanged.
   - **Status & Security Controls:** Preserved (`Status`, `Require MFA`, `Maker`, `Checker`), gated by `capabilities.manageSecurity`.
   - **Direct Authority Assignment (`<PgAuthorityMatrix mode="user" />`):**
     - Automatically computes `inherited` from the currently selected `Assigned Roles` in real time.
     - Lets the administrator add **Direct Grants (+)** or apply **Direct Deny Overrides (−)** visually using the exact same grouped card grid as Role Management.
     - Includes `"Reset all direct overrides"` utility button.
   - **Live Effective Access & Diff Preview (`<PgAuthorityDiff />`):** Summarizes role changes, direct grant additions/removals, deny overrides, and SoD warnings before submitting.
2. **Admin User Detail Page (`admin-front/src/pages/users/[id].tsx`):**
   - Replaces the raw `<MetaPill>` list in the read-only `Authorities` card with `<PgAuthorityMatrix mode="user" readonly />` so viewers see every effective permission organized by domain with `From Role` vs `Direct Grant` vs `Denied` provenance.
   - Embeds the upgraded `UserAccessFields` inside the `Access management` card.
3. **Admin Users List Quick-Inspect (`admin-front/src/pages/users/index.tsx`):**
   - Upgrades the user edit overlay from `FormModal size="lg"` to a spacious **`PgDrawer` (`width="960px"`)** so the multi-column `PgAuthorityMatrix` card grid has ample breathing room.
   - Upgrades the **Invite Internal User** modal/drawer: replaces `<PgTextField placeholder="user:read, merchant:read" />` with **Assigned Roles** multi-select + an expandable `"Optional direct authority overrides"` section hosting `<PgAuthorityMatrix mode="user" density="compact" />`.
   - Enhances the Users table columns: shows assigned role badges + direct override delta badge (e.g., `Finance (+2 / −1)`) and adds a `Role` filter backed by `/admin/roles`.

### 7.5 Approvals Drawer Integration (`admin-front/src/pages/approvals/`)

Update `admin-front/src/pages/approvals/approvalPresentation.ts` and `admin-front/src/pages/approvals/index.tsx` (plus `components/`):
- Recognize `subjectType === "ACCESS_ROLE"` alongside `"USER"`.
- Render `<PgAuthorityDiff />` in the Approvals detail drawer so checkers inspect human-readable domain cards, role deltas, direct grant/deny deltas, SoD alerts, and affected user counts instead of raw JSON field diffs.

### 7.6 Merchant Portal Reuse (`merchant-front/src/pages/team/index.tsx`)

As a final alignment step, replace the legacy group-checkbox list in `merchant-front/src/pages/team/index.tsx` and delete `merchant-front/src/features/AuthoritiesPicker/index.tsx` by mounting `@pg/ui`'s `<PgAuthorityMatrix mode="user" />` configured with the closed 17-authority `MERCHANT_AUTHORITY_CATALOGUE` grouped into 5 merchant domains (`Links`, `Payments`, `Wallets & Statements`, `Operations & POS`, `Developer & Team`).

---

## 8. Bilingual i18n (English & Arabic) & Accessibility / RTL Specification

- Add `admin-front/src/constants/i18n/roles.ts` and register it in `admin-front/src/plugins/i18n.ts`.
- Provide complete 1:1 EN/AR translations for:
  - All 10 domain group titles and subtitles
  - All 53 canonical authority titles and plain-language descriptions
  - All access-level badges (`Read` / `قراءة`, `Write` / `تعديل`, `Approve` / `اعتماد`, `Admin` / `إدارة`), provenance badges (`From Role` / `من الدور`, `Direct Grant` / `منح مباشر`, `Denied` / `مستثنى`), SoD warning titles/descriptions, checklist items, and page copy.
- **RTL & Accessibility Rules:**
  - Group accent borders use `border-inline-start: 4px solid var(...)` (renders on the left in English, right in Arabic).
  - Canonical colon keys (`finance:write`) and role slugs (`kyb_senior`) render with `direction: ltr; unicode-bidi: isolate` when `Show technical keys` is enabled.
  - All interactive controls pass `bun run ui:audit`, `bun run ui:icons:check`, and Playwright `a11y.spec.ts` checks.

---

## 9. Phased Implementation Roadmap (R0–R6) & Verification Plan

| Phase | Scope | Primary Files | Verification Gate |
| :--- | :--- | :--- | :--- |
| **R0** | Closed Admin Authority Catalogue, SoD rules, `ApprovalSubjectType::AccessRole` | `backend-rs/crates/pg-domain-auth/src/{lib,admin_authorities}.rs`, `backend-rs/crates/pg-domain-gov/src/subject.rs` | `cargo test -p pg-domain-auth -p pg-domain-gov`, `cargo clippy` |
| **R1** | PostgreSQL 18 migration (`access_roles`, `access_role_authorities`, `user_access_roles`, `users` override columns), lossless backfill, transactional `authorities_map` materializer, `execute_access_role` in `pg-gov-exec`, updated `user_state_version` | `backend-rs/db/migrations/*`, `backend-rs/crates/pg-gov-exec/src/commerce.rs`, `backend-rs/bins/core-rs/src/cli/admin.rs` | `core-rs migrate lint`, `core-rs schema snapshot --check`, `core-rs schema check-sql-objects --strict`, `cargo test -p core-rs --test migrate_pg`, `REQUIRE_DB_TESTS=1 cargo test -p core-rs --test evolution_e2e` |
| **R2** | `core-rs` & `admin-edge` `/roles/**`, `/authorities/:key/holders`, and extended `/users` endpoints + contract mappers | `backend-rs/bins/core-rs/src/routes/{admin_system,admin_writes}/**`, `backend-rs/bins/admin-edge/src/{routes,schemas,contract}.rs` | `core-rs routes check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check` |
| **R3** | `@pg/ui` domain tokens, `PgAuthorityMatrix`, `PgAuthorityDiff`, `CATALOG.md`, unit tests, remove dead legacy `AuthoritiesPicker` files | `packages/ui/src/tokens/{fintech-2026,components}.css`, `packages/ui/src/inputs/PgAuthorityMatrix.tsx`, `packages/ui/src/data/PgAuthorityDiff.tsx`, `packages/ui/test/*` | `bun run ui:audit`, `bun run ui:icons:check`, `bun run ui:typecheck`, `bun run ui:test` |
| **R4** | Admin Roles directory (`/roles`), Create/Edit Role workspace (`/roles/new`, `/roles/:id`), Comparison & Reverse-Lookup drawers, Approvals `ACCESS_ROLE` diff, EN/AR `i18n/roles.ts` | `admin-front/src/pages/roles/**`, `admin-front/src/pages/approvals/**`, `admin-front/src/constants/i18n/roles.ts`, `admin-front/src/router/index.ts`, `admin-front/src/layouts/sections.tsx` | `cd admin-front && bun run type-check && bun run test:unit && bun run build`, `cd tests && bun run test:unit` |
| **R5** | User Direct Authority Assignment overhaul (`UserAccessFields.tsx`, `/users/:id`, `/users` drawer, Invite User) + Playwright E2E coverage | `admin-front/src/components/users/*`, `admin-front/src/pages/users/*`, `tests/e2e/admin/{roles,users,approvals-subjects}.spec.ts` | `admin-front` type-check/unit/build + `tests` unit (`userAccess.test.ts`, `ui-authorities.test.ts`) + Playwright `roles.spec.ts`, `users.spec.ts`, `approvals-subjects.spec.ts` |
| **R6** | Merchant portal `PgAuthorityMatrix` alignment, Admin Guide / Academy / Companion doc updates, canonical `project-design/` sync | `merchant-front/src/pages/team/index.tsx`, `admin-front/src/content/guide/**`, `project-design/parts/**`, `project-design/TRACKER.md` | `merchant-front` build, `admin-front` `content:guide`, `companion-app` `content:check`, `bun scripts/project-design/check.ts`, `git diff --check` |

---

## 10. Open Decisions & Risks Register

1. **Blast Radius on Editing Widely Shared Roles:** Updating a role assigned to many users triggers `sessions_invalid_before = now()` for affected users whose authority set shrank, forcing re-login on next request. *Mitigation:* Display an explicit blast-radius user count before maker submission and in the checker's approval drawer; only bump `sessions_invalid_before` when effective authorities are **removed** (purely additive grants let existing sessions continue or pick up new permissions on refresh/next login).
2. **Retention of `"UserRole"` Enum Track vs. Pure Role-Based Checker Routing:** Keeping `users.role` as the governance track avoids rewriting `domain_checker_roles()` across 32 `ApprovalSubjectType` variants and preserves `sandbox_mirror` JWT parity. *Future evolution:* A later phase can optionally derive checker track eligibility from a role's `governance_track` once multi-track rules are finalized.
3. **Single-Open-Approval Contention on Popular Roles:** Because `approval_requests_single_open_access_role_idx` enforces one open `ACCESS_ROLE` request per role, two concurrent admins proposing edits to the same role receive `409 APPROVAL_ALREADY_PENDING` with a direct link to the pending approval, preventing silent overwrites.
4. **Catalogue Synchronization (`core-rs` ↔ `ADMIN_UI_PROJECTION` ↔ `routeAuthorities.ts`):** Adding any new backend route authority in future work must add its metadata to `pg-domain-auth::ADMIN_AUTHORITY_CATALOGUE` and `i18n/roles.ts`. A unit test in `tests/unit/ui-authorities.test.ts` and `core-rs` route policy check will assert zero uncatalogued admin authorities exist across mounted routes.
5. **Wildcard `*` Governance:** The `*` authority bypasses granular scoping and should never be present in default roles; `PgAuthorityMatrix` isolates `*` in a collapsed high-caution section at the bottom of Group 10, displays a `SOD_WILDCARD_GRANT` warning whenever selected, and locks it unless the acting administrator already holds `*`.
