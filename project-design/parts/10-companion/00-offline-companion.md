---
id: companion.offline
title: Offline Android Companion
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: admin-payment-investigations-2026-12-28
code:
  - companion-app
  - design/06-ui/pg_companion_offline_android_app.md
design_sources:
  - design/06-ui/pg_companion_offline_android_app.md
  - design/07-guides-and-academy/guide_system_design_and_content.md
  - design/07-guides-and-academy/academy_system_design_and_content.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - companion-app/tests/content.test.ts
  - companion-app/tests/markdown.test.ts
  - companion-app/tests/search.test.ts
  - companion-app/tests/lab-scoring.test.ts
  - companion-app/tests/updates.test.ts
  - companion-app/tests/transform-parity.test.ts
  - companion-app/tests/crypto-parity.test.ts
  - companion-app/tests/evolution-policy.test.ts
  - companion-app/scripts/check-content.ts
  - companion-app/build-apk.sh
gaps:
  - No Android device or emulator was connected; the last signed APK was built and verified with `apksigner` but not installed, so airplane-mode, notification-delivery-after-reboot and real-device performance checks remain.
  - The content-only OTA client is implemented and signed-manifest generation is verified, but no private update endpoint is hosted; APK releases carry the latest content by default.
  - Official certification exams, the exam question bank and team view are intentionally excluded. The app provides practice checks, labs and a practice exam only.
  - The six simulators are compact offline reimplementations of the admin tools, not pixel-for-pixel ports; their engines mirror the Rust transform/crypto/policy behaviour and are covered by parity tests.
---

# Offline Android Companion

## 1. Purpose and scope

PG Companion (`companion-app/`, application ID `ly.paymentgateway.companion`) is a private, offline-first Android application containing the complete Admin Interactive Guide and the learner-facing Employee Academy. It is a standalone workspace and does not import runtime code from `admin-front` or `backend-rs`.

It exists so staff can read the guide and practise Academy material away from the live admin portal. It has no login, no server progress sync, no backend calls and no analytics. Official certification exams are deliberately excluded because their question bank and answer keys must never leave the server.

The approved blueprint is `design/06-ui/pg_companion_offline_android_app.md`; the implementation contract is `companion-app/BLUEPRINT.md`.

## 2. Content pipeline

The app mirrors the canonical content at build time:

1. `companion-app/scripts/sync-content.ts` runs the canonical extractors `admin-front/scripts/extract-guide-content.ts` and `admin-front/scripts/extract-academy-content.ts` with output paths redirected into `companion-app/.cache/`.
2. `scripts/build-bundle.ts` validates counts, ids, cross-document links, lesson reading/check references, lab references, exam-bank leakage, external URLs and private-key markers. It writes `public/content/bundle.json` and `manifest.json`.
3. The exam bank and server catalog stay in `.cache` and are never copied into the app.
4. `scripts/check-content.ts` re-runs the extractors and fails if the committed snapshot is stale or if `admin-front` generated content has drifted.

The current snapshot (2026-12-17):

| Guide | Count | Academy | Count |
| :--- | ---: | :--- | ---: |
| Books | 15 | Tracks | 8 |
| Articles | 148 | Modules | 12 |
| Arabic article overlays | 148 | Lessons | 58 |
| Glossary terms | 173 | Lesson checks | 116 |
| Safeguard cards | 27 | Exam-pool questions | 242 (49 critical) |
| Safeguard checklist items | 123 | Labs / tasks | 18 / 104 |
| Situations | 36 | Exams | 8 |
| Reading paths | 8 | Drills | 13 |
| Quick answers | 75 | Learner pages | 7 |
| Context screens | 33 | | |
| Error codes / edge cases | 19 / 140 | | |

The exam bank has 242 questions with keys but is not in the bundle.

## 3. Application

The client is Vue 3 + TypeScript + Vite + Capacitor 8. It uses hash routing, no Vuetify, no remote UI assets, and a self-contained markdown renderer with callouts, guide links, glossary auto-linking, heading ids, table/diagram handling and simulator placeholders.

Article and lesson tables keep a `9.5em` minimum column width and scroll horizontally inside a focusable wrapper (themed thin scrollbars, contained overscroll) on narrow screens; cells use `overflow-wrap: normal`, so a long identifier is never broken letter by letter.

The clarity renderer matches the Admin Guide: parenthetical reference dumps become a per-section **Related** tray of typed pills; bare inline links use a short natural title; `:::summary` renders an "In plain words" banner and `:::refs` renders a "Where to go next" footer; tapping a guide/screen/playbook pill opens a **reference preview sheet** with a short body, **Keep reading here** and **Open full page →**. The sheet is dismissible by backdrop, Escape or its close button.

Screens:

- Today: continue reading, deterministic daily brief, reading rhythm, role reading path.
- Guide: home, book, article reader, glossary, safeguard cards, playbook, 140 edge cases, quick answers/error codes, six simulators.
- Academy: tracks, modules, lessons, practice checks, all 18 labs with offline scoring, drills, help pages and a practice exam.
- Saved: article/lesson bookmarks, section bookmarks, highlights and notes.
- Search: offline MiniSearch over guide and academy.
- Settings: theme, text size, serif reading font, language/RTL, reading path, reminders, export/import, content updates, versions.

The six simulators are Transform Sandbox, Crypto Lab, Ledger Explorer, Visible Rails Explainer, Attempt State Explorer and the Evolution Policy Lab. The first five mirror the admin tools; the Evolution Policy Lab evaluates flags, previews retries and computes an SLA over the Libya calendar using the same rules as `pg-config`/`pg-workers`. The transform and crypto engines are parity-tested against `pg-flow-engine`/`pg-crypto` behaviour.

Progress, bookmarks, reading positions, highlights and settings use Capacitor Preferences. Notes/highlights and downloaded content bundles use Capacitor Filesystem. No critical state is stored only in WebView localStorage.

## 4. Reminders and reading experience

Reading reminders are opt-in, scheduled with `@capacitor/local-notifications` as inexact, Doze-friendly one-shot reminders for a rolling window. The app re-arms them on launch/resume and the plugin restores them after boot. Reminders are skipped when the user already read that day or the chosen time falls inside quiet hours. Android 13+ notification permission is requested only when the user enables reminders.

The reading experience avoids punitive streak mechanics: a weekly reading rhythm with rest days, a deterministic daily brief, focus mode, bookmarks, highlights, notes, light/dark/sepia themes, adjustable typography, subtle completion feedback and native app shortcuts (Continue, Search, Saved, Guide). Installation is private; the APK and content bundle must not be published publicly.

## 5. Updates and signing

Content-only updates are signed manifests plus a bundle:

- `bun run content:key` creates the Ed25519 content key in `.keys/` and writes the public key to `public/content/public-key.txt`.
- `COMPANION_UPDATE_BASE_URL=... bun run release:content` writes `release/content-<hash>.json` and `release/manifest.json` with a signature over the bundle SHA-256.
- The client verifies the pinned signature, bundle SHA-256 and schema before writing a versioned file and switching the active pointer atomically. A bad update falls back to the APK bundle. Content updates are data-only and cannot execute code.
- Rollback protection: the signature covers only the bundle SHA-256, so manifest dates are not authenticated. `installUpdate` compares the bundle's own `meta.generatedAt` (inside the checksummed bytes) against the installed content and refuses an older one. A future versioned signature over `appId|contentVersion|contentHash|generatedAt|bundleSha256` would also authenticate `contentVersion`/`minAppVersion` (open).

APK releases use a separate long-lived release keystore generated on first local build at `.keys/companion-release.jks` (password in `.keys/keystore.env`, 0600, gitignored). The same package name and signing key are required for in-place updates. The APK is signed and verified with `apksigner`; `allowBackup` and cleartext traffic are disabled, and the exact-alarm permission is removed because reminders are intentionally inexact.

`.github/workflows/companion.yml` builds and tests on content changes, publishes a private release when the signing secrets are present, and can be run manually. Signing secrets are exposed only to default-branch builds. Content OTA needs a private HTTPS endpoint; without one, APK releases carry the latest content.

## 6. Build

`companion-app/build-apk.sh` (also `bun run apk`) performs content sync, content check, typecheck, tests, web build, Capacitor sync, Gradle APK build, signing, `apksigner` verification, copy to `release/` and SHA-256/build-info generation. It detects a JDK 21 installation (including `$HOME/.jdks/temurin-21`), Android SDK platform 36 and build-tools. `--offline-snapshot`, `--debug`, `--install` and `--skip-tests` are available.

The last recorded signed build (2026-11-06) was a 3.8 MiB APK with SHA-256 `75960424c47ca254a009a4c91156584a8c03a5eaaf15cf7ead245b66d4e1f013`. The content snapshot was regenerated on 2026-12-17 and is covered by `content:check`.

## 7. Verification

- `bun run content:check` passes against the canonical extractors.
- `bun run typecheck` passes.
- `bun test` passes **72 tests in 8 files**: content integrity (15 books/148 articles/173 terms/75 quick answers/27 cards/36 situations/18 labs/116 checks), markdown rendering (callouts, links, tables, reference extraction), offline search, all 18 lab-scoring vectors, signed updates, transform parity (39 operations), crypto parity and Evolution policy evaluation.
- Web Playwright smoke covers 24 routes at 360/390/768 px, light/dark/sepia, English/Arabic chrome, with no horizontal overflow or console errors.
- The signed APK passes `apksigner verify`; the content manifest signature and bundle SHA-256 were independently verified.
- Not run: installation on a physical device or emulator, airplane-mode smoke, notification delivery after reboot, and real-device performance measurements.

## 8. Source references

- `design/06-ui/pg_companion_offline_android_app.md`
- `design/07-guides-and-academy/guide_system_design_and_content.md`
- `design/07-guides-and-academy/academy_system_design_and_content.md`
- `companion-app/BLUEPRINT.md`
- `companion-app/README.md`

## 9. Change history

- 2026-11-06: initial Companion implementation and signed APK.
- 2026-11-07: clarity renderer and content pass.
- 2026-12-02: Historical counts (15/147/147 Arabic/166/27/36/73/33; 12 modules/58 lessons/116 checks/242 questions/18 labs/104 tasks/13 drills); six simulators; 72 tests; transform/crypto/Evolution parity suites.
- 2026-12-17: Content refreshed for the provider redesign (15 books/148 articles with 148 Arabic overlays/173 terms/75 quick answers/33 screens; Academy 12 modules/58 lessons/116 checks/242 questions/18 labs/104 tasks/8 exams/13 drills/7 pages); `content:check` and 72 tests pass.
- 2026-12-17 (audit closure): Companion bundle synced to the final provider/sandbox implementation and regenerated from canonical snapshots (`content:check`, typecheck, 72 tests pass); no APK rebuild/device install was performed in this closure pass (GAP-050/051 remain open for device/OTA verification).

The December 28 snapshot includes the English and Arabic operator guide updates for payment lookup, wallet sections and inbound webhook diagnostics.
