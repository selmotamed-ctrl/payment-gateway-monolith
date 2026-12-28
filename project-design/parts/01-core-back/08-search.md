---
id: core.search
title: Global Search
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: admin-payment-investigations-2026-12-28
code:
  - backend-rs/crates/pg-search/src/**
  - backend-rs/bins/core-rs/src/routes/search.rs
  - backend-rs/bins/core-rs/src/routes/search/providers.rs
  - backend-rs/bins/core-rs/src/routes/admin_evolution.rs
  - backend-rs/bins/admin-edge/src/dispatch.rs
  - backend-rs/bins/admin-edge/src/limits.rs
  - admin-front/src/components/search/**
  - admin-front/src/composables/useOpenQuery.ts
  - admin-front/src/layouts/default.tsx
tests:
  - backend-rs/crates/pg-search/src/**
  - backend-rs/bins/core-rs/src/routes/search/tests.rs
  - tests/unit/global-search.test.ts
  - tests/e2e/admin/global-search.spec.ts
gaps:
  - Providers run sequentially on the main pool; the Rust pool set has no replica router, so the `readThroughReplica` path of the old service is not reproduced.
  - The audit provider reads the core `audit_log` table; a deployment with a dedicated audit database reports that provider partial instead of querying the dedicated store.
  - `SearchScope` (`pg-search::scope`) is implemented and unit-tested but no HTTP route uses it yet; merchant-facing search is not mounted.
  - Token kind is parsed (`SHA256_HEX`, `EMAIL`, `PHONE`, `ID_OR_REF`, `FREE_TEXT`) but no provider narrows on it.
  - Several operator-relevant columns are absent from provider WHERE clauses (audit request id/client IP, attempt link key, merchant support fields).
  - The palette sends only query and limit; the All/Records/Pages/Guide tabs are client-side.
  - There is no deep-search concurrent-load benchmark; the 2026-12-12 V5 check measured single-client latency on a 520,000-attempt disposable database.
  - Search results now carry provider identity metadata (provider source/environment/family/provenance) on payment attempts, gateways, routes and credential sets, and `providerFamily` is searchable for gateways/attempts; provider source/environment are displayed as subtitle/meta rather than a dedicated provider filter.
  - Schema 54 / 83 migrations adds object-storage plane isolation (migration 81), crypto-profile tolerance (migration 82) and durable Sandbox refund operations (migration 83); search queries/route inventory remain at 672 routes and targeted provider tests pass on scratch PostgreSQL; the integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored).
---

# Global Search

## 1. Purpose and scope

Global search is the admin back-office deep-search feature that finds records across 21 domain groups and links the operator to the canonical page or drawer for the record.

It owns:

- the pure query/rank/scope library in `pg-search` (`query.rs`, `rank.rs`, `types.rs`, `scope.rs`, `fts.rs`);
- the provider SQL in `core-rs` (`routes/search/providers.rs`);
- the core internal route `POST /internal/admin/search` (`routes/search.rs`);
- the mTLS admin BFF limiter and forwarding in `admin-edge`;
- the admin-front command palette (`Ctrl+K` / `Cmd+K`), local page/guide search, recent queries and the client-side target registry; the guide-only palette uses `Ctrl+Shift+K` / `Cmd+Shift+K`;
- the `useOpenQuery` deep-link composable that opens a record from a query parameter.

It does not own domain authorization policy (core is the enforcement point), the underlying record APIs, or the guide content itself.

## 2. Design intent (extracted and synthesized from ./design)

The historical deep-search design defines a federated, plugin-based search:

- the server exposes a fixed set of record groups, each with an explicit authority predicate;
- providers fetch candidates independently and decide whether to appear based on the actor's authorities;
- a shared parser understands free text, UUID/reference, email, phone variants and scoped tokens such as `type:merchant` and `status:ACTIVE`;
- ranking is deterministic: exact field matches rank above prefix matches, which rank above substring matches, with recency as a tie-breaker;
- sensitive fields are never returned in results; audit/AML data is filtered by confidentiality rules;
- the admin BFF rate-limits search per session;
- the frontend registry maps each server group to a route/drawer target and enforces the same route visibility on the client;
- `useOpenQuery` turns a search result into a one-shot deep link (`?open=<id>`) that the destination page opens and then clears.

The design's "20 groups" is stale: the working tree registers **21** providers (the `credential_set` group is the 21st). Its stronger claims are not reproduced:

- the search is not full-text across all fields; it is a set of `ILIKE`/`contains` filters with an Arabic-normalised fallback, scored in memory over a small candidate window;
- providers run sequentially (not concurrently) and only on the main pool;
- token kind does not narrow the provider set;
- the rate limiter is per admin-edge process, not a shared Redis limiter;
- there is no concurrent-load benchmark for deep search; the 2026-12-12 check measured single-client SQL latency on a 520,000-attempt disposable database.

## 3. As-built architecture

### 3.1 The 21 provider groups

`pg-search/src/types.rs` declares `SearchType` and `PROVIDERS: [ProviderSpec; 21]`. `core-rs/routes/search/providers.rs` implements SQL for all 21, in the same execution order.

| Order | Type | Aliases | Access predicate |
| ---: | :--- | :--- | :--- |
| 10 | `merchant` | `merchants`, `mer`, `store` | `merchant:read` |
| 20 | `payment_attempt` | `attempt`, `attempts`, `tx`, `transaction`, `payment` | `attempt:read` and `merchant:read` |
| 30 | `operator_case` | `case`, `cases` | `case:read` or `operator:read` |
| 40 | `gateway_inquiry` | `inquiry`, `inquiries` | `case:read` or `operator:read` |
| 50 | `approval` | `approvals`, `maker_checker` | `approval:read` |
| 60 | `join_request` | `onboarding`, `join`, `kyb` | `kyb:read` or `compliance:read` |
| 70 | `kyb_document` | `doc`, `docs`, `document` | `kyb:read` or `compliance:read` |
| 80 | `dispute` | `disputes`, `chargeback` | `dispute:read` |
| 90 | `adjustment` | `adjustments`, `refund`, `fee_adjustment` | `finance:read` |
| 100 | `cashout` | `cashouts`, `payout`, `withdrawal` | `cashout:read` |
| 110 | `reconciliation_run` | `recon`, `reconciliation`, `statement` | `reconciliation:read` |
| 120 | `aml_case` | `aml` | confidential AML (`COMPLIANCE`/`MLRO` role or `aml:read`/`aml:write`) |
| 130 | `aml_screening` | `screening` | confidential AML |
| 140 | `aml_rule` | `aml_rules` | confidential AML |
| 150 | `aml_report` | `str`, `sar`, `regulatory_report` | confidential AML |
| 160 | `gateway` | `gateways`, `gw` | `gateway:read` |
| 165 | `credential_set` | `credential_sets`, `credentials`, `credential` | `credential:read`/`credential:write` or `gateway:read`/`gateway:write` |
| 170 | `rail` | `rails` | `gateway:read` |
| 180 | `route` | `routes`, `rail_route` | `gateway:read` |
| 190 | `user` | `users`, `staff`, `admin` | `user:read` or `security:read` |
| 200 | `audit_log` | `audit`, `logs` | `security:read` |

Merchant tax/registration fields are searchable only for sensitive-access actors; the merchant provider adjusts both its WHERE clause and its ranking signals for the actor, so a non-sensitive actor gets no match rather than a redacted row. The credential-set provider never selects `entriesCiphertext` or the mTLS certificate (a test asserts the projection).

### 3.2 Registry and execution

`SearchProviderRegistry` semantics live in `pg-search::types` (`all_ordered`, aliases, `ProviderSpec`). `execute` is `routes/search.rs::search_inner`:

1. Validates the body against the strict request contract: trimmed query length 2–120, optional `types` array (each 1–64 characters), limit 1–10 default 5; unknown keys are `400 INVALID_BODY`.
2. Rejects unknown requested types with `400 SEARCH_TYPE_UNSUPPORTED` before any provider runs.
3. Parses the query (`parse_query_with_limit`) and applies `type:`/`is:`/`kind:` alias scoping. An unknown alias is ignored; a matched alias intersects with any explicit `types` filter.
4. Iterates providers in registration order, filtering by the explicit set, `can_access` and `implemented`.
5. Runs each provider with `take = limit * 3`; a provider error marks the response `partial = true` and is logged (the term and results are never logged).
6. Ranks each provider's candidates and slices to the limit; a group is emitted only when it has at least one item.
7. Returns `{ query, groups, total, tookMs, partial }` with `Cache-Control: no-store, no-cache, must-revalidate`.

The staff request needs one of `STAFF_READ_AUTHORITIES` (OR semantics). There is no 750 ms slow-query log in the Rust route.

### 3.3 Parser and token kinds

`pg-search::query::parse_query`:

- trims and caps raw input at 120 characters and enforces the 2-character minimum;
- recognizes `type:`, `is:` and `kind:` aliases for scoped types;
- recognizes `status:` and `merchant:`;
- keeps the remaining tokens as the term;
- builds Libyan phone variants for `+218`, `00218`, leading-zero national numbers and nine-digit local numbers;
- classifies the term as `SHA256_HEX`, `EMAIL`, `PHONE`, `ID_OR_REF` or `FREE_TEXT`.

`TokenKind` is reported on the parsed query but no provider narrows on it; it is used indirectly by phone-variant generation and id/reference filters. `HARD_LIMIT_CAP` is 50 for the internal parse function; the admin route applies the stricter 1–10 contract so the edge and the core agree.

### 3.4 Arabic normalisation and the FTS helper

`pg-search::fts` mirrors the database function installed by migration `20261201090000_evolution_database_v2`:

- `normalize_arabic_fts` strips tashkeel/tatweel and normalises `أ إ آ ٱ → ا`, `ى → ي`, `ة → ه`, `ؤ → و`, `ئ → ي`, lowercases Latin and collapses whitespace.
- `build_simple_prefix_tsquery` builds a safe conjunction `token:* & token:*` expression for `to_tsquery('simple', …)`.

Providers do not use `tsvector` ranking. Each provider's text predicates are built by `or_like`, which adds an extra `pgw_normalize_arabic(column) LIKE '%' || normalized || '%'` branch when the term contains Arabic characters and the `arabic_fts_search` feature flag is on. The flag is read per provider run (`admin_evolution::feature_flag_enabled`) and defaults to enabled if the read fails. The database installs the matching GIN expression indexes.

### 3.5 Ranking and sanitization

`pg-search::rank` scores every candidate from three signal classes:

| Signal class | Exact | Prefix | Substring |
| :--- | ---: | ---: | ---: |
| `exactFields` | 1000 | 750 | 450 |
| `primaryTextFields` | 900 | 650 | 350 |
| `secondaryTextFields` | 250 | 200 | 150 |

An unmatched candidate still gets 100, so a provider can return a record whose searchable fields are related (for example a nested merchant) below every real match. `rank_and_slice` deduplicates by result id, sorts by score descending, then timestamp descending, then id ascending, slices to the limit and reports `truncated` when more than the limit survived.

`sanitize_hit` keeps only `id`, `title`, `subtitle`, `reference`, `status`, `merchantId`, `operatorCaseId` and scalar `meta` values, and drops any key matching a forbidden name or fragment:

- ciphertext, secret, password, payout, bank, match list, `beforeJson`, `afterJson`, `rawPayload`, tax id, tax number, registration number, commercial registry.

It is a defensive allow-list plus deny-list; it does not redact text inside allowed fields.

### 3.6 Provider query pattern

Each provider builds parameterised SQL with a status scoping helper and an `OR` array of `ILIKE '%' || $n || '%'` predicates. The term reaches PostgreSQL only as a bind value; wildcards are composed in SQL, never concatenated in Rust. Nested relations are searched with `EXISTS`/joins. Each provider selects a narrow projection, orders by its domain timestamp and limits to `take`. Every enum column in a provider projection is cast with `::text` before sqlx decodes it; a missing cast makes `fetch_all` fail on the first returned row and marks the whole search `partial` (the `adjustments.type` cast was missing until 2026-12-12, so any term matching an adjustment hid that group and set `partial`).

Examples:

- `merchant` searches id, legal/trade/display name, contact email/phone and conditionally tax/registration, plus phone variants.
- `payment_attempt` searches id, reference, provider/gateway/network reference, idempotency key and nested merchant trade/legal name. Its SQL is tiered by term length: terms of three or more characters first try the newest 20,000 attempts through the covering `(created_at DESC, id DESC)` index and fall back to the unbounded GIN-driven branches when the window holds fewer than `take` matches; terms shorter than three characters cannot use the trigram GIN, so the covering index is walked with early stop over the newest **2,000** attempts (`LIMIT take` inside a materialised CTE, response joins after it). If that bounded window holds fewer than `take` matches, the query falls through to the unbounded OR branches, so the result is still the exact newest-`take` set. On the 2026-12-12 520,000-attempt fixture (remote 16-core host, three paired trials): common `PA` 81.6 ms → 0.41 ms, old-match `QZ` 52.2 ms → 34.8 ms (bounded window + fallback), absent `ZZ` 49.9 ms → 31.7 ms; an earlier unbounded short-term variant was 110–115 ms for the last two terms.
- `operator_case` searches the case reference/title/summary/subject and nested attempt/merchant references.
- `join_request`, `kyb_document`, `dispute`, `adjustment` and `cashout` search the relevant references and nested merchant names.
- `reconciliation_run` searches run references and file names.
- `approval` searches subject type/id and related references.
- `gateway`, `credential_set`, `rail` and `route` search codes/names/operator, with nested rail/gateway names for routes.
- `user` searches id, email, phone and phone variants.
- `provider_source`/`provider_environment` are selected and shown in subtitles/meta for payment attempts, gateways, routes and credential sets (with `provider_family` searchable on gateways); a provider-identity filter is not yet a first-class search facet.
- `audit_log` reads the core `audit_log` table through the main pool.

### 3.7 Core route and BFF

Core route: `POST /internal/admin/search` (`routes/search.rs`). It requires a staff session and `STAFF_READ_AUTHORITIES`, parses the JSON body with the route's limit, and returns `no-store`.

Admin BFF (`admin-edge`):

- forwards `/api/v1/admin/search` to `/internal/admin/search`;
- applies a sliding-window limiter of 120 requests per 60 s keyed on `sha256(client_ip|subject)`, so token rotation does not create a new bucket;
- expired buckets are swept; the map refuses new keys rather than growing without bound;
- answers `429 SEARCH_RATE_LIMITED` with `Retry-After`;
- access logging redacts query-string credentials and tokens.

### 3.8 Admin palette and local commands

`admin-front/src/components/search/GlobalSearchPalette.tsx` implements:

- a dialog palette opened by the app-bar trigger and the global `Ctrl+K`/`Cmd+K` shortcut;
- a 250 ms debounce before the server call;
- a minimum of two characters for record search, while page and guide search can run on shorter input;
- cancellation of the previous request through `AbortController` and a sequence guard;
- a 60-second in-memory session cache for non-partial responses;
- an 8-entry recent-query store in `localStorage`;
- tabs for All, Records, Pages and Guide;
- local page search over navigation items and local guide search via `searchGuideFn`;
- partial/error banners and keyboard navigation;
- result rendering through `SearchResultRow` with safe highlighting.

`localCommands.ts` searches the navigation catalogue and guide entries; it does not query the server. The guide palette is a separate surface bound to `Ctrl+Shift+K`.

### 3.9 Client target registry and access checks

`admin-front/src/components/search/targets.ts` registers one target plugin per server type with icon, bilingual group/kind labels, a primary route name, optional additional route names and a `resolveTarget` function. A payment hit opens `PaymentAttemptDetail` by ID. Its navigation parent is `Transactions`. A merchant ID is no longer required for navigation. Target shapes include:

- route-param targets such as `MerchantDetail`, `OperatorCaseDetail`, `JoinRequestDetail`, `KybReviewDetail`, `GatewayWizard` and `AdminUserDetail`;
- drawer targets with `?open=<id>` for approvals, disputes, adjustments, cashouts, reconciliations, AML cases/screenings/rules/reports, rails, routes and audit logs;
- a `?highlight=<id>` target for credential sets;
- a search-prefill fallback for gateway inquiries when no operator case is linked.

`filterAndNormalizeServerGroups` drops any group without a registered plugin, drops groups whose primary/additional route is not visible to the user, resolves each item to a target, validates it and re-checks the target route. Route visibility checks authorities, roles and the visible route-name set with parent lineage. This is advisory UI filtering; core remains the authority.

### 3.10 `useOpenQuery`

`admin-front/src/composables/useOpenQuery.ts`:

- watches a query parameter (default `open`);
- normalizes string or array values;
- uses loaded rows first unless `alwaysFetchDetail` is set;
- otherwise calls the page's `fetchById`;
- invokes `onOpenRecord` once per id and guards against reactive re-opens;
- calls `onNotFound` on null or failure;
- exposes `clearOpenQueryParam()` and `isResolvingOpenQuery`.

It is used by approvals, AML cases/screenings/rules/reports, disputes, adjustments, cashouts, reconciliation, rails, routes, applications and audit logs. The one-shot guard means a page must clear or change the query parameter to re-open the same record.

## 4. Contracts and invariants

- Request body is strict: no unknown keys. Query is trimmed, 2–120 characters. Limit is 1–10 and defaults to 5.
- A response group only contains authorized providers. `partial = true` when at least one authorized provider fails.
- Unknown requested types are rejected in core before any provider runs.
- Scoped type aliases narrow the requested set only when at least one alias resolves; an unknown alias does not silently disable all search.
- Result items never include ciphertext, secrets, payout/bank details, AML match-list data, audit before/after JSON, raw payloads or tax/registration fields. The sanitizer is the last line of defence; providers should not select forbidden fields in the first place.
- `id`, `title` and all returned scalar fields are coerced to strings; empty optional fields are omitted.
- The frontend must not render a result whose target route is not visible to the user.
- `useOpenQuery` opens a record once per id per mount; destinations must fetch the record when it is not in the loaded page.
- BFF search responses are non-cacheable (`no-store`). The client cache is memory-only and only stores non-partial responses.
- The BFF limiter is advisory abuse control, not an authority boundary. Core applies its own authentication and provider predicates.

## 5. Data / API / config / deployment surface

### APIs

| Layer | Method and path | Notes |
| :--- | :--- | :--- |
| Core | `POST /internal/admin/search` | mTLS internal route, staff session, `no-store` |
| Admin BFF | `POST /api/v1/admin/search` | mTLS to core, 120 req/min per `(ip, subject)`, `no-store` |
| Admin front | `v1/admin/search` | via the shared API client |

Request:

```json
{ "query": "PG-12345", "types": ["payment_attempt"], "limit": 5 }
```

Response:

```json
{
  "query": "PG-12345",
  "groups": [{ "type": "payment_attempt", "items": [], "truncated": false }],
  "total": 0,
  "tookMs": 4,
  "partial": false
}
```

### Data dependencies

- Core OLTP tables: merchants, attempts, links, operator cases, gateway inquiry schedules, approvals, join requests, KYB documents, disputes, adjustments, cashouts, reconciliation runs, AML cases/screenings/rules/reports, gateways, credential sets, rails, routes, users.
- Audit table: `audit_log` in the core database.
- GIN trigram and Arabic-expression indexes support the `ILIKE` filters; they are not used for `ts_rank`.
- The payment-attempt provider probes the newest 20,000 attempts (covering recency index) for every non-UUID term, then falls back to an exact trigram-GIN-driven `MATERIALIZED` id CTE (attempt columns) and a per-merchant covering-index `LATERAL` for merchant-name matches. The GIN path must be forced: under `ORDER BY created_at DESC LIMIT n` PostgreSQL otherwise walks the covering recency index and filters the whole table (697 ms measured vs 4.9 ms), and the parameterised merchant join flips to a generic plan that walks all attempts (293 ms) unless the per-merchant `LIMIT` bounds it.

### Configuration

| Key | Purpose |
| :--- | :--- |
| `DATABASE_URL` | Main pool used by every provider |
| `AUDIT_DATABASE_URL` | Dedicated audit service; not wired to the search provider in this build |
| `DATABASE_REPLICA_URLS` | Accepted by the pool set, but the search route does not select a replica |
| `READ_REPLICA_MAX_LAG_MS` | Replica lag ceiling; unused by this route |
| Feature flag `arabic_fts_search` | Enables the `pgw_normalize_arabic` predicate branch |

### Frontend routes and components

- `admin-front/src/components/search/GlobalSearchPalette.tsx`
- `admin-front/src/components/search/targets.ts`
- `admin-front/src/components/search/api.ts`
- `admin-front/src/components/search/localCommands.ts`
- `admin-front/src/components/search/recents.ts`
- `admin-front/src/components/search/SearchResultRow.tsx`
- `admin-front/src/composables/useOpenQuery.ts`
- `admin-front/src/layouts/default.tsx` (palette wiring and shortcuts)

## 6. Operational usage

- Use `Ctrl+K`/`Cmd+K` in the admin portal to open the record palette; `Ctrl+Shift+K` opens the guide palette. `?` opens the shortcut help.
- Type at least two characters for record search. Page and guide results can appear earlier.
- Use the filter tabs to switch between all results, records, pages and guide entries. Tabs are applied client-side over the returned groups.
- Use `type:merchant`, `status:ACTIVE` or `merchant:<uuid>` tokens inside the query to scope server-side. The UI does not expose a separate type picker.
- Results open the canonical detail page or a drawer with the record id. The destination page uses `useOpenQuery` to load the record if it is not in the current page data.
- If a group is missing from the response, check the actor's authorities and the core log for a provider failure. A `partial: true` response means another group may still be usable.
- If search returns 429, wait for `Retry-After`. The limiter is per admin-edge process; a multi-node deployment can produce inconsistent limits until a shared limiter is introduced.
- If a just-written record is missing from a list, read the canonical detail endpoint; the search route does not accept the `x-pg-min-lsn` watermark in this build.

## 7. Status and deviations

### Implemented

- The 21-group server registry with aliases, order and authority predicates.
- Strict request validation, scoped type/status/merchant tokens and Libyan phone variants.
- Arabic-aware predicates behind the `arabic_fts_search` feature flag, matching `pgw_normalize_arabic` and its GIN indexes.
- Deterministic in-memory ranking with exact/prefix/substring weights and recency tie-break.
- Sensitive-field sanitization and per-provider narrow projections.
- Partial-result semantics on provider failure.
- Admin BFF proxy with per-process `(ip, subject)` rate limiting and no-store headers.
- Frontend palette with debounce, abort, sequence guard, session cache, recents, local pages/guides, keyboard navigation, RTL support and partial/error states.
- Client target registry for every server type and route/drawer deep links.
- `useOpenQuery` one-shot deep links across the wired pages.
- Unit and E2E coverage for parser/ranking/sanitization, client registry, recents, palette behaviour and deep links.

### Partial

- Execution model: providers are sequential and main-pool only. A slow provider delays every later group; there is no replica routing.
- Audit search: the provider reads the core `audit_log` table. A dedicated-audit deployment does not get audit rows here and reports the provider partial.
- Token kind: `TokenKind` exists but no provider uses it to narrow the set.
- Missing fields: several schema columns are not in any provider WHERE clause. Examples: merchant `supportEmail`, `supportPhone`, `businessCategory` and `country`; payment attempt link key and attempt-group fingerprint; audit `requestId` and `clientIp`; KYB `docType` (scored, not filtered) and `storageKey`.
- Frontend types filter: the palette sends only `query` and `limit`. The All/Records/Pages/Guide tabs do not send a `types` array, so server work is not narrowed by tab.
- Rate limiting: in-memory per edge process, not shared across admin-edge nodes.
- Merchant scope: `pg-search::scope` defines the merchant/attempt/transaction narrowing and is unit-tested, but no merchant search route mounts it.

### Missing / deferred

- SQL-side full-text ranking (`tsvector`, `websearch_to_tsquery`, `ts_rank`).
- Cursor pagination or "show all" for a group. Each group is capped at 10 and the palette displays at most that slice.
- Typo tolerance/fuzzy matching beyond trigram-backed substring filters, prefix expansion or synonyms.
- Cross-group deduplication (the same attempt can appear under multiple groups).
- A shared/distributed rate limiter.
- A deep-search scale benchmark with realistic record counts, broad queries, 21 providers and p95 latency.
- Search analytics (zero-result queries, slow providers).
- Saved searches or per-user search history on the server.
- Server-side `types` filtering from the UI tabs.

### Known bugs / risks

- Candidate truncation: `take = limit * 3` before ranking means a provider with many substring matches can return three mediocre rows and miss the exact match.
- `compute_match_score` returns 100 for a row with no matching signals; if a provider's fetch filter is broader than its signals (nested relation matches), unrelated-looking rows can survive.
- Merchant tax/registration fields are searchable only for sensitive-access actors, and only selected for those actors. A non-sensitive actor searching a tax id gets no match rather than a redacted result. Product decision, not a bug.
- The audit provider does not search `requestId` or `clientIp`. Operators must use the audit list endpoint for those fields.
- The palette client cache does not include the actor/authority set in its key. After a role change in the same tab session, a cached group can remain visible until the 60-second TTL expires; the target-route filter still applies.
- `filterAndNormalizeServerGroups` silently drops a group if the client target registry lacks its type, so a server/client version skew hides results without an error.
- `useOpenQuery` marks an id handled before the fetch completes. If the fetch fails transiently, the same id will not retry until the query parameter changes or the component remounts.
- No test asserts multi-node rate-limit or shared-cache behaviour, because neither exists.

## 8. Verification and tests

Relevant test files:

- `backend-rs/crates/pg-search/src/*.rs` — parser, token kinds, phone variants, Arabic normalisation and tsquery, ranking weights, sanitizer, scope helpers.
- `backend-rs/bins/core-rs/src/routes/search/tests.rs` — DB-gated provider/authority/route tests (skips when PostgreSQL is unreachable) and the request-contract unit tests.
- `tests/unit/global-search.test.ts` — client target registry, local commands, recent-query storage, highlighting, access filtering.
- `tests/e2e/admin/global-search.spec.ts` — app-bar trigger vs drawer guide search, `Ctrl+K` on every route (including the guide), `Ctrl+Shift+K` for the guide palette, debounce, Enter-to-open, one-character behaviour, mocked API.
- 2026-12-17 campaign (audit closure): provider identity metadata added to search results (provider-fact catalog extension); `core-rs` search route/provider tests, root unit tests (62 files / 681 pass) and mocked Playwright (admin+merchant+checkout 176 pass / 11 live skips) passed; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). No scale benchmark was rerun.

Commands:

```bash
cd backend-rs && cargo test -p pg-search
cd backend-rs && cargo test -p core-rs routes::search
cd tests && bun run test:unit
cd tests && bunx playwright test -c playwright.config.ts -g "global search"
```

The `pg-search` suite is pure. The core route suite needs PostgreSQL 18 and skips otherwise. The Playwright suite uses mocked API responses. There is no live-stack deep-search scale test and no benchmark.

## 9. Source references

### Old design sections

- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#1-executive-summary--why-a-declarative-plugin-architecture-is-required`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#2-product-behavior--ux-contract`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#3-api-contract--shared-security-predicates`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#4-server-side-plugin-architecture-core-back`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#5-admin-bff-layer-admin-back`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#6-frontend-plugin-registry--global-command-palette-admin-front`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#7-universal-one-shot-deep-link-composable-useopenquery--page-wiring`
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#3-2-outbox-driven-read-models--uncompromised-20-group-deep-search-on-replicas`

### Code paths

- `backend-rs/crates/pg-search/src/{lib,types,query,rank,scope,fts}.rs`
- `backend-rs/bins/core-rs/src/routes/search.rs`
- `backend-rs/bins/core-rs/src/routes/search/providers.rs`
- `backend-rs/bins/core-rs/src/routes/search/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_evolution.rs` (feature flag read)
- `backend-rs/bins/admin-edge/src/{dispatch,limits,access_log}.rs`
- `backend-rs/db/migrations/20261201090000_evolution_database_v2/migration.sql` (`pgw_normalize_arabic`, GIN indexes)
- `admin-front/src/components/search/**`
- `admin-front/src/composables/useOpenQuery.ts`
- `admin-front/src/layouts/default.tsx`

### Generated appendices

- `project-design/appendices/api-route-matrix.md` — search routes across core, BFF and portal
- `project-design/appendices/schema-catalog.md` — indexed search columns and schema fields
- `project-design/appendices/test-inventory.md` — global-search test files and skip conditions

## 10. Change history

- 2026-11-03 — Initial canonical extraction. Records the 20 providers, registry, parser, ranking weights, authority predicates, BFF limiter, palette/targets/`useOpenQuery`, and the actual gaps: dormant `supportsTokenKind`, missing fields, no full-text search, per-process limiter and no deep-search scale benchmark.
- 2026-11-06 — Credential-set provider added (21st group).
- 2026-12-02 — Rewritten for the Rust implementation: `pg-search` + provider SQL, 21 groups, Arabic FTS flag, sequential/main-pool execution and the missing replica/merchant-scope work. Retired the `core-back`/Prisma paths.

## Campaign v2 (2026-12-08)

- The `arabic_fts_search` flag is read once per search request (was once per provider, up to 21
  flag queries); the payment-attempt fallback uses a `MATERIALIZED` GIN CTE for rare terms and a
  per-merchant covering-index `LATERAL` for merchant names (see the provider section).

## 2026-12-17 audit remediation

Search providers for payment attempts, gateways, routes and credential sets now select and expose the provider identity columns (`provider_source`, `provider_environment`, `provider_family`, `provenance`) in result subtitles and `meta` (`providerSource`/`providerEnvironment`/`providerFamily`/`provenance`); gateway `provider_family` is part of the text predicates. This accompanies the Fake Rails/Sandbox redesign provider-identity rollout; legacy rows show no badge rather than a guessed class.
