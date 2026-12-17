# fake-rails-front

Tester console and hosted-checkout simulator for the mandatory Fake Payment Rails tier. It is a Vue 3.6 Vapor + `@pg/ui` + TSX SPA built with Vite.

This is a developer/test surface, not a payer product. It can approve a payment without money moving, forge webhook signatures, drop callbacks, show redacted wire bodies and generate anomalous statements. It talks to `fake-rails-rs` (`backend-rs/bins/fake-rails-rs`) through the same origin; the Fake Rails backend is mandatory in every deployment and production-hardened. The console is an internal tester surface and never controls official production providers.

## 1. Routes and pages

`src/router/index.ts` uses HTML5 history mode. Public routes are `/login` and `/hosted/*`; all others require the tester JWT.

| Route | Page | Purpose |
| :--- | :--- | :--- |
| `/login` | `pages/login/index.tsx` | Single tester login (username/password, stored JWT). |
| `/dashboard` | `pages/dashboard/index.tsx` | Readiness checks (health, provider catalogue, transactions, webhooks, accounts, statements), metrics, live wire feed and pending transaction actions. |
| `/providers` | `pages/providers/index.tsx` | Provider catalogue: generated manuals from `docs/providers` and live `/portal-api/providers` descriptors, with collection-mode/auth/search filters. |
| `/providers/:code` | `pages/providers/[code].tsx` | Provider contract viewer: overview/auth/endpoints/lifecycle/webhooks/errors/testing/reconciliation/examples/changelog, endpoint table, OpenAPI/AsyncAPI/manifest downloads and descriptor details. |
| `/merchants` | `pages/merchants/index.tsx` | Provider credential management (issue/rotate/revoke, one-time secret display) and provider test personas from the manifests. |
| `/transactions` | `pages/transactions/index.tsx` | Filtered transaction list, detail/wire tab (redacted step events), hosted-session/checkout-helper preview, manual state actions and webhook delivery replay/tamper/send-now. |
| `/accounts` | `pages/accounts/index.tsx` | Test accounts, holds, movements, clearing pools, presets and reset/restore controls. |
| `/scenarios` | `pages/scenarios/index.tsx` | Per-rail chaos scenario editor (presets, failure chance, latency, webhook behavior) and scenario audit. |
| `/webhooks` | `pages/webhooks/index.tsx` | Webhook delivery inspection, replay/tamper, send-now and composed webhook firing (including dispute events). |
| `/statements` | `pages/statements/index.tsx` | Generate/download CSV/JSON/XLSX settlement statements with controlled anomalies and recent statement list. |
| `/diagnostics` | `pages/diagnostics/index.tsx` | Health/readiness probe results for the portal API and backend. |
| `/help` | `pages/help/index.tsx` | Tester quick-start, glossary, presets, error hints and links to provider docs. |
| `/hosted/redirect/:sessionId` | `pages/hosted/redirect/[sessionId].tsx` | Public interactive hosted redirect checkout page. |
| `/hosted/widget-frame` | `pages/hosted/widget-frame.tsx` | Embedded Moamalat/MPGS widget iframe page. |
| `/:pathMatch(.*)*` | redirect | Redirects to `/dashboard`. |

## 2. UI system, theme and i18n

- Uses the shared `@pg/ui` design system (Vapor primitives, tokens, tables, dialogs, drawers, toasts, page header) through the `@pg/ui` alias; workspace layout rules live in `src/styles/portal.css` (no per-portal token stylesheet or legacy shim UI).
- `src/plugins/i18n.ts` loads the full English/Arabic catalogue (`src/constants/i18nCatalogue.ts`, ~880 lines of key → `[en, ar]` pairs), stores `locale-name` in localStorage, sets `lang`/`dir` (`rtl` for Arabic) and is wired to `@pg/ui`'s locale controls (with `useLocale`/`PgThemeLanguageControls`). The shell carries light/dark theme switching via `src/state/theme.ts`.
- The tester session JWT remains in `localStorage` (`fake-rails-token`, with `fake-rails-user`); a `401` clears the session and redirects to `/login` except under `/hosted`.

## 3. Provider documentation assets

`vite.config.ts` defines a `virtual:provider-docs` plugin and dev/preview middleware. It reads:

- `../provider-contracts/<provider>/v1/manifest.json` for provider summaries, personas and descriptors;
- `../docs/providers/<provider>/v1/*` (README, authentication, endpoints, lifecycle, webhooks, errors, testing, reconciliation, examples, changelog, OpenAPI 3.1, AsyncAPI 3.0) and `../docs/providers/INDEX.md`.

At build time it emits every doc under `dist/provider-docs/**` plus `manifest.json` copies and `provider-docs/index.json`; dev/preview serves `/provider-docs/**` with traversal guards. Never hand-edit `docs/providers/**` or `provider-contracts`; regenerate with `bun scripts/provider-contracts/build.ts` (`--check` gate).

## 4. Environment and build

| Key | Default | Purpose |
| :--- | :--- | :--- |
| `VITE_FAKE_RAILS_API` | `http://127.0.0.1:4104` | Dev-server/preview proxy target for `/portal-api`, `/rails`, `/sdk`, `/hosted`, `/health`. |
| `VITE_MY_TAILSCALE` | unset | Optional extra `allowedHosts` entry for dev/preview. |

Commands:

```bash
cd fake-rails-front
bun install
bun run dev        # Vite dev server on :5104
bun run build      # vue-tsc --build && vite build (includes provider-docs assets)
bun run build:fast # Vite build without vue-tsc/minify
bun run preview    # preview the build
bun run type-check # vue-tsc --build
bun run test:unit  # tests/catalogue.test.ts + tests/helpers.test.ts (11 unit tests)
```

The deployment engine builds the SPA when Fake Rails is enabled and serves `dist` behind the Fake Rails Nginx vhost (HTTPS/TLS and narrow tester allowlist in production).

## 5. Tests and known limitations

- `bun run test:unit` runs 11 unit tests in two files: `tests/catalogue.test.ts` checks that every catalogue entry has distinct Arabic text and every literal `t()` key/label map used by the portal resolves to an entry; `tests/helpers.test.ts` covers the markdown documentation renderer, checkout-origin/redirect safety, formatting/status helpers and localized error mapping.
- Playwright coverage lives in `tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts` (login page shell/viewport/locale/theme geometry) and `tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts` (mocked-API journeys for dashboard readiness/pending actions, providers/docs, accounts/clearing, scenarios, webhooks replay/composer, statements, diagnostics/help and EN/AR RTL). Both mock APIs (the portal spec mocks `/health` and `/portal-api/**`, the surface spec mocks `/portal-api/**` and `/hosted/**`); no live-stack portal journey is recorded yet.
- Generated provider-docs assets are baked into `dist` at build time; a contract change requires rebuilding the portal. The backend `/control/providers/...` and `/portal-api/providers/...` docs endpoints are descriptor-derived and may lag the generated manuals.
- The SSE live feed uses a short-lived `stream-ticket`; there is no replay cursor, so a reconnect loses events emitted while disconnected.
- Statement generation is download-only; it does not push statements into core reconciliation.
- Provider authentication applies to `/rails/*` and `/providers/{provider}/v1/*` when required by the backend; the tester portal's own `/portal-api` uses its JWT. HTTP mutations carrying `Idempotency-Key` on `/rails/*`, `/providers/*`, `/portal-api/*` and `/control/*` are persisted/replayed by the backend.

## 6. References

- Canonical design parts: `project-design/parts/06-fake-rails/02-chaos-and-tester-portal.md`, `00-backend-architecture.md`, `01-protocol-matrix.md`, `03-core-integration.md`.
- Provider documentation: `provider-contracts/README.md`, `docs/providers/INDEX.md`.
- Backend: `backend-rs/bins/fake-rails-rs/README.md`.
