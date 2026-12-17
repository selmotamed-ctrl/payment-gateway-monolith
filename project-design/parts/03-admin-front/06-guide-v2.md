---
id: admin-ui.guide-v2
title: Admin Guide v2
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - admin-front/scripts/extract-guide-content.ts
  - admin-front/src/content/guide/**
  - admin-front/src/content/guide/ar/**
  - admin-front/src/components/guide/**
  - admin-front/src/pages/guide/**
  - admin-front/src/router/index.ts
  - admin-front/src/layouts/default.tsx
  - packages/ui/src/layout/PgPageHeader.tsx
  - admin-front/src/styles/guide.css
design_sources:
  - design/07-guides-and-academy/guide_system_design_and_content.md
  - design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md
tests:
  - tests/unit/guide-content.test.ts
  - tests/unit/guide-search.test.ts
  - tests/unit/guide-widgets.test.ts
  - tests/unit/guide-markdown-refs.test.ts
  - tests/e2e/admin/guide-reader.spec.ts
  - tests/e2e/admin/guide-palette.spec.ts
  - tests/e2e/admin/guide-context.spec.ts
  - tests/e2e/admin/guide-safeguard.spec.ts
gaps:
  - Counts are asserted by the extractor and content test; any change must update the design and `meta.json` together.
  - The guide drawer/search chrome is bilingual; drawer summaries and card titles are English-only (see `04-contextual-help.md`).
---

# Admin Guide v2

## 1. Status

The Admin Interactive Guide from `design/07-guides-and-academy/guide_system_design_and_content.md` is implemented and is the only guide in the admin portal. This part records the v2 delivery and its invariants; the authoritative description is `03-guide-and-academy.md`.

Delivered:

- **Guide:** 15 books, 148 articles, 173 glossary terms, 27 safeguard cards (123 checks), 36 situations, 8 reading paths, 75 quick answers, 19 error codes, 140 edge cases and a 33-screen context map. All 148 articles have a reviewed Arabic overlay (`articles.ar.json`), and the reader switches language/RTL live; a missing overlay would fall back to English. The 2026-12-17 provider redesign added `b06-18` and updated the Gateway/Sandbox/provider-model articles. Book 14 covers Evolution configuration, flags, workers, sandbox sync, tokens v2, events/webhooks/OpenAPI, MT940/camt.053, Ed25519/JWKS and Vault v2/RLS.
- A deterministic extractor and committed JSON under `src/content/guide/generated/`; Arabic overlays under `src/content/guide/ar/`.
- Eight guide routes: home, book, article, glossary, tools, playbook, cards and edge cases.
- Markdown reader with callouts, diagram fences, tables, stable heading ids, safe article/card/situation/glossary links, first-occurrence glossary popovers, automatic "Related" trays and reference previews.
- MiniSearch command palette with Arabic-aware normalisation, grouping, recents and keyboard navigation.
- Contextual help button/drawer driven by the 33-screen context map, mounted by `PageHeader`.
- 26 wired safeguard actions (of 27 cards); Continue is disabled until all required checks are ticked.
- Five client-only simulators with published test vectors.
- Guide read tracking in the shared Academy progress JSON with a `localStorage` fallback.
- Unit, content, widget and Playwright coverage listed in the frontmatter.

## 2. Key invariants

1. Article prose is extracted from the design; it is never typed into TSX.
2. Generated JSON is committed and byte-stable; the content test re-runs the extractor and compares bytes.
3. Counts are asserted; a content change that alters a count updates the design table and `meta.json`.
4. Arabic articles are human-reviewed overlays; the reader never machine-translates. An overlay for an unknown id fails extraction, and a missing overlay falls back to English.
5. Simulators use `decimal.js` and never `eval`/`new Function`.
6. Safeguards are additional to, not a replacement for, maker-checker and existing confirmations.
7. Guide routes need no authority; every admin may read the guide.
8. The guide contains no live data, secrets or external links.
9. Link targets survive rewrites; the clarity gate labels bare references and the readers shorten them at render time.

## 3. Verification

```bash
cd admin-front && bun run content:guide && bun run type-check && bun run test:unit && bun run build
bun scripts/overhaul-guide-and-academy-clarity.ts --check
cd tests && bun run test:unit
cd tests && bunx playwright test --project=admin e2e/admin/guide-reader.spec.ts e2e/admin/guide-palette.spec.ts e2e/admin/guide-context.spec.ts e2e/admin/guide-safeguard.spec.ts
```

## 4. History

- 2026-11-04 — v1 delivery (14 books / 137 articles) and the initial page set.
- 2026-11-07 — clarity overhaul and 101-article rewrite.
- 2026-11-25 — accuracy sweeps.
- 2026-12-02 — Historical counts: 15 books, 147 articles with 147 Arabic overlays, Book 14 Evolution.
- 2026-12-17 — Provider redesign content update: 15 books, 148 articles (148 Arabic overlays), 173 glossary terms, 75 quick answers, 33 context screens; new article `b06-18` and updated Gateway/Sandbox provider-model articles.
