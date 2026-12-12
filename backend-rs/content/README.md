# content/

Canonical server-side content shared by the Rust core and the frontend extractors.

## `academy/`

Written by `admin-front/scripts/extract-academy-content.ts` (`bun run content:academy`) and
embedded into `core-rs` at build time (`routes/admin_academy`, `routes/checkout/academy`):

- `catalog.json` — tracks, modules, lessons and labs (no answers), used for eligibility, badges and
  the public certificate verification.
- `exam-bank.json` — exam-pool questions **with answer keys** and the eight exam blueprints. Never
  served to a client.

These files are deterministic extractor output; do not hand-edit them.

### Coexistence with the TypeScript core (P9-T08, 2026-11-29)

The TypeScript core still loads `core-back/content/academy/{catalog,exam-bank}.json` at runtime
(`core-back/engine/academy/catalog.ts`) and several tests read that path. Until the P10 cutover
removes the TS backend, a default extractor run writes the canonical pair here **and** mirrors it
byte-identically to `core-back/content/academy/`. The mirror is skipped when
`ACADEMY_EXAM_BANK_PATH`/`ACADEMY_CATALOG_PATH` name explicit files (the Companion snapshot and the
content test use that mode) or when `ACADEMY_SKIP_COMPAT_MIRROR=1`.

At cutover: delete `core-back/content/academy/`, drop the mirror from the extractor, and update
`tests/unit/academy-content.test.ts` and `tests/e2e/admin/academy-live.ts` to the canonical path.
