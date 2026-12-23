# The Part Wall — UAT Studio

A standalone, zero-dependency Bun application (`Bun.serve` + `bun:sqlite` + `Bun.build`) for
read-only verification and preparation on the Payment Gateway Monolith. It presents one
screen-by-screen tutorial wall plus a small Data Lab. It has no old migration comparison
screens, no admin log browser, no pasted-log storage and no pasted-token features.

## Build, typecheck and test

```bash
cd uat-studio
bun install --frozen-lockfile
bun run build       # builds dist/index.html, dist/app.js and dist/app.css
bun run typecheck   # tsc --noEmit
bun test
```

Run locally after building:

```bash
cd uat-studio
bun run start       # http://127.0.0.1:5299
```

## The Part Wall

- **42 routes** across Home, Case A (prep + 7 actions), Case B (prep + B0–B4), All areas A01–A18
  with the A13 vault page, Data Lab and its three action pages, States, Help, Reset and Notes.
- **40 read-only verifiers** backed by core, admin-edge, merchant-edge and checkout-edge
  endpoints. Each check returns `PASSED`, `FAILED`, `BLOCKED` or `NOT_VERIFIED` with observed
  facts, expected facts, a reason, a fix hint and evidence. Nothing outside Data Lab mutates
  product data.
- **Data Lab (3 actions):** `prepare-case-a`, `reset-case-a` and `find-case-b`. Preparation runs a
  live preflight, requires the authored confirmation phrase for mutating actions, and executes
  only the scoped preparation/reset; it never performs the behaviour under test.
- **Arabic chrome scope:** the header, navigation, buttons, labels and status wording switch to
  Arabic with right-to-left chrome, while the authored tutorial body stays left-to-right English.

## Server security

- The UAT server itself binds **loopback only** (`127.0.0.1:5299`).
- Every API call requires a per-browser session cookie plus the `x-pg-uat-csrf` CSRF header;
  origins and hosts are allowlisted, responses carry CSP/nosniff/frame-deny headers and no CORS
  headers, and secrets are redacted before storage or display.
- The deployed portal behind nginx is protected by HTTP basic auth on port `8448`.

## Credentials and environment

Identity passwords are never stored in the unit or an env file. The deployed
`pg-uat-studio.service` uses systemd `LoadCredential=<ID>:<file>` with uppercase IDs and
root-owned `0400` files:

| Credential key / `LoadCredential` id | File |
| :--- | :--- |
| `UAT_DATA_LAB_PASSWORD` | `/etc/pg/credentials/pg-uat-studio/uat_data_lab_password` |
| `UAT_OPERATOR_PASSWORD` | `/etc/pg/credentials/pg-uat-studio/uat_operator_password` |
| `UAT_VERIFIER_PASSWORD` | `/etc/pg/credentials/pg-uat-studio/uat_verifier_password` |
| `UAT_CASE_B_OWNER_PASSWORD` | `/etc/pg/credentials/pg-uat-studio/uat_case_b_owner_password` |

The server resolves each password from `$CREDENTIALS_DIRECTORY/<UPPERCASE_ID>` first, then the
matching env key (an absolute existing file path or the raw value). Identity emails and plane
targets are non-secret env keys: `UAT_DATA_LAB_EMAIL`, `UAT_OPERATOR_EMAIL`, `UAT_VERIFIER_EMAIL`,
`UAT_CASE_B_OWNER_EMAIL`, `UAT_ADMIN_API`, `UAT_MERCHANT_API`, `UAT_CHECKOUT_API`,
`UAT_ADMIN_PORTAL_URL`, `UAT_MERCHANT_PORTAL_URL`, `UAT_CHECKOUT_PORTAL_URL`,
`UAT_FAKE_RAILS_PORTAL_URL`, `UAT_PUBLIC_CHECKOUT_URL`, `UAT_ALLOWED_HOSTS`,
`UAT_PUBLIC_ORIGIN`, `UAT_LAB_MERCHANT_ID`, `UAT_PORT`, `UAT_HOST` and `UAT_DB_PATH`
(default `/var/lib/pg-uat/uat-studio.sqlite`).

## Local deployment

From the repository root with the operator's local env file:

```bash
./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose
```

The deploy seeds the four UAT identities in stage 13d, delivers the four credential files to
stage 13e without putting passwords in the unit, rebuilds/installs the bundle and restarts
`pg-uat-studio`. Check `http://127.0.0.1:5299/api/health` for `version: "2.0.0"`,
`schemaVersion: 2` and `summary: { screens: 42, steps: 18, areas: 18, actions: 3, verifiers: 40 }`.
