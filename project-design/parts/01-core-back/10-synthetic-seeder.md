---
id: core.seeder
title: Synthetic Seeder
status: implemented
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/core-rs/src/seed/data/emulator/**
  - backend-rs/bins/core-rs/src/cli/**
  - backend-rs/bins/core-rs/src/cli/**
  - backend-rs/crates/pg-config/src/**
  - backend-rs/crates/pg-ledger/src/projection.rs
  - backend-rs/crates/pg-objstore/src/**
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/crates/pg-deploy-config/src/**
design_sources:
  - design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md
  - design/13-sandbox/testing_live_emulator_and_synthetic_seed_plan.md
tests:
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/bins/core-rs/tests/seed_base_db.rs
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/bins/fake-rails-rs/tests/**
gaps:
  - The synthetic history seeder requires a non-production testing-server deployment with a valid signed attestation and Fake Rails, a matching database execution plane (`system_execution_plane.plane` and `allow_fake_rails=true` on Live) and an emulated provider baseline; it does not provision providers itself. Provision that baseline with `core-rs seed testing-live-providers` (attested non-production testing server Live, explicit deploy opt-in `SEED_TESTING_LIVE_EMULATORS=true`), `core-rs seed sandbox-providers` (Sandbox), or admin configuration.
  - The DB-backed COMPACT fixture test (`db_tests.rs`) is opt-in through `SYNTHETIC_SEED_DB_TESTS`/`DATABASE_URL`; without it the writer, Vault/object-storage enrichment and SQL audit are only proven by the in-memory invariant suite.
  - Baseline gateway versions are created at deploy time, so attempts pinned to them predate the version row (`created_at`); the baseline rows are not backdated.
  - Reference collections (`rails`, `railFields`, `railRoutes`, `widgets`, `redirects`, `pollPolicies`) are read, never written (expected from the baseline seed).
  - Not generated: `gateway_inquiry_schedules`, `background_jobs`, `kyb_revalidation_requests` (the enricher adds up to 12), `outbox_events`/`audit_outbox` (would double-project the read models), WITHDRAWN disputes, EXECUTING adjustments, the SUBTRACTED cash-out state, negative-balance showcase wallets.
  - Disputes are only generated for platform-cleared (`PLATFORM_CLEARING`) payments.
  - `amlCases` is a floor: rule-driven holds can exceed the profile volume; `reconciliationItems` is an upper bound capped by the settled attempts the history can feed.
  - The safety gate verifies the process plane, the database `system_execution_plane` row/flags and the signed runtime policy context, but not the physical hostname; the bulk writer is still not transactional/resumable.
  - `pgctl release` does not execute the synthetic seeder; `pgctl up` runs it in Stage 13c when `seed.run_synthetic` is enabled (after Nginx and Stage 13a/13b provider bootstrap), and operators can also run it manually.
  - Fake Rails runs a dedicated PostgreSQL 18 store in deploys/launchers and both provider bootstraps issue independent provider credentials via the control API sealed in the Vault; the synthetic seeder's Fake Rails handshake/bulk sync uses HTTP or internal-CA HTTPS with explicit `x-pg-plane` headers, and has no dedicated multi-host soak evidence.
---

# Synthetic Seeder

## 1. Purpose and scope

The synthetic seeder builds a deterministic, multi-year operational history for a designated non-production testing-server deployment wired to the Fake Payment Rails emulator. It exists so the portals, lists, filters, reconciliation, AML, operator cases, ledger checkpoints, daily-balance read models and dashboard views have realistic data without copying production records.

It owns:

- the five-layer safety gate;
- the three scale profiles and environment parsing;
- the chronological simulation clock and Libyan market seasonality;
- the nine domain generators plus route health and checkpoints;
- the in-memory 56-collection dataset;
- the topological, chunked bulk writer;
- the daily-balance and merchant/route read-model projections;
- Fake Rails transaction/event synchronization;
- KYB and reconciliation-statement enrichment through the shared object vault;
- the completed-run registry in `platform_settings`;
- the in-memory and post-seed invariant audit.

It does not own the baseline seed (reference data vs. provider blueprints) or the Fake Rails emulator implementation. Since 2026-12-17 `core-rs seed base` no longer seeds provider blueprints; the Sandbox database is provisioned by `core-rs seed sandbox-providers` (alias `seed fake-rails`), and an attested non-production testing server's Live database can be provisioned by the explicit opt-in `core-rs seed testing-live-providers` (alias `testing-live-emulators`) or by configuring emulated integrations through the normal admin integration flow. The seed is optional and must never run against production.

The implementation is the Rust binary command `core-rs seed synthetic` (`bins/core-rs/src/synthetic_seed`, about 14k lines). The CLI uses the already-loaded `CoreConfig` to re-verify the signed testing-server attestation at run time and derive the policy context (`execute_verified`). `pgctl up` runs it in Stage 13c after Nginx and provider bootstrap; `pgctl release` does not execute the seeder.

## 2. Design intent (extracted and synthesized from ./design)

The historical seeder specification describes:

- a test-server-only seeder guarded by an explicit environment declaration and a live Fake Rails handshake;
- three scale profiles (COMPACT, STANDARD, STRESS) with a multi-year span;
- realistic Libyan market seasonality: weekday/weekend rhythm, Ramadan/Eid peaks, salary-day spikes and historical outages;
- coverage of the entire schema, including every attempt state, ledger templates, checkpoints, reconciliation, disputes, AML and maker-checker queues;
- a two-phase design: build an in-memory chronological graph, then bulk-write it in foreign-key order;
- Fake Rails bulk synchronization so inquiries, refunds and statement reconciliation hit the emulator coherently;
- encrypted KYB document payloads, not fake plaintext;
- a post-seed audit that proves zero ledger drift and balanced entries.

The implementation keeps the two-phase design, the safety gate and the audit. Differences:

- the dataset has 56 collections; 48 are written by the `WRITE_ORDER`, and two more tables (`gl_account_shards`, `gl_shard_checkpoints`) are upserted after the journal lines, for 50 written tables;
- the safety gate derives the declared testing-server state from the verified runtime policy context, checks the database execution-plane row/flags and inspects only emulated provider gateways/hosts; the bulk writer is not transactional;
- `amlCases`/`reconciliationItems` are bounds, not exact counts.

## 3. As-built architecture

### 3.1 Safety gate

`synthetic_seed/safety.rs` implements five checks before any context is created, plus a database-plane check before writes:

1. The CLI `seed synthetic` uses `CoreConfig::runtime_policy_context(now)` (signed Ed25519 testing-server attestation re-verified on every call for signature, keyring, deployment binding and expiry) and `SafetyConfig::apply_verified_policy` so raw `TESTING_SERVER=true` in an unverified environment cannot unlock Live emulated seeding. Production or an invalid/expired attestation fails closed (`SEEDER_BLOCKED_PRODUCTION`/`SEEDER_BLOCKED_NOT_TEST_SERVER`); the legacy `IS_TEST_SERVER` alias is honoured only for unverified test fixtures and never unlocks production.
2. The shared provider policy allows `EMULATED` providers for the deployment environment + execution plane (`EXECUTION_PLANE`, default `LIVE`).
3. `FAKE_RAILS_ENABLED === "true"` and `FAKE_RAILS_PUBLIC_BASE_URL` is set — otherwise `SEEDER_BLOCKED_FAKE_RAILS_DISABLED`.
4. `FAKE_RAILS_ALLOWED_HOSTS` is non-empty and every configured emulated gateway base URL host is in that set (`SEEDER_BLOCKED_EXTERNAL_HOST_DETECTED`; invalid URLs/empty baseline fail closed). The reference loader only selects `EMULATED_FAKE_RAILS`/`EMULATOR` gateways and their target-plane children; official production/sandbox gateways are not used as synthetic baseline.
5. A live `POST /portal-api/internal/seeder-handshake` with `x-fake-rails-seeder-token` and `x-pg-plane` must return `ok=true`, `ready=true` and `executionPlane` equal to the target plane within 10 seconds (`SEEDER_BLOCKED_FAKE_RAILS_UNREACHABLE`, `SEEDER_BLOCKED_FAKE_RAILS_NOT_READY`, `SEEDER_BLOCKED_FAKE_RAILS_PLANE_MISMATCH`). The client supports `http://` and internal-CA `https://`; missing/invalid CA fails closed and never disables certificate verification.

Before any write, `assert_database_plane` reads `system_execution_plane(id=1)` and requires `plane` to equal `EXECUTION_PLANE` and (for Live) `allow_fake_rails=true` (`SEEDER_BLOCKED_DATABASE_PLANE` / `SEEDER_BLOCKED_DATABASE_PLANE_FLAGS`). The baseline pre-flight requires at least one emulated gateway/version, an ACTIVE route and a non-revoked PLATFORM credential set for that plane (`SEEDER_BLOCKED_NO_EMULATED_PROVIDER_BASELINE`, naming `core-rs seed testing-live-providers` or `core-rs seed sandbox-providers`). `--dry-run` runs layers 1–4 and the baseline check without writing or calling the handshake.

The CLI never exposes `TESTING_SERVER`, `IS_TEST_SERVER`, `NODE_ENV` or the Fake Rails variables as flags: a command line must not be able to declare a production host a test server. `--skip-fake-rails-sync` skips only layer 5 and the bulk sync; layers 1–4, the DB plane check and the emulated baseline stay mandatory.

The gate does not inspect the database hostname (it verifies the database's own plane metadata/flags); rows in the seeder dataset are bound to the target plane: `gateway_environments.env`, `gateway_auth.env`, `credential_sets.env`, `confirmation_channels.execution_plane`, `payment_links.env`, `payment_attempts.env` and `access_tokens.env` all carry the target plane so the plane-fence triggers accept them and a Live/Sandbox run cannot mix environments.

### 3.2 Configuration and profiles

`synthetic_seed/config.rs` defines:

- `SyntheticProfile = COMPACT | STANDARD | STRESS`;
- 19 `ProfileVolumes` fields;
- `PROFILES` with the three volume sets (byte-identical to the historical table);
- `SyntheticSeedOptions::from_env()` reading `SYNTHETIC_SEED_PROFILE` (or `SYNTHETIC_DATA_PROFILE`), `SYNTHETIC_SEED_KEY` (or `SYNTHETIC_DATA_SEED`), `SYNTHETIC_DATA_NAMESPACE`, `SYNTHETIC_SEED_YEARS_SPAN`/`SYNTHETIC_YEARS_SPAN`/`SYNTHETIC_DATA_YEARS`, `SYNTHETIC_SEED_VERBOSE` and `SEED_PLAINTEXT_SECRETS`/`SYNTHETIC_SEED_PLAINTEXT`.

| Profile | Merchants | Payment links | Attempts | Recon items | Operator cases | Approvals | Years |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| COMPACT | 65 | 8,500 | 15,000 | 12,000 | 450 | 160 | 3.5 |
| STANDARD | 250 | 65,000 | 120,000 | 95,000 | 2,900 | 900 | 3.5 |
| STRESS | 1,200 | 280,000 | 500,000 | 400,000 | 11,500 | 4,000 | 4.0 |

Every volume field drives generation directly. `yearsSpan` is used by the timeline; the value must be a number in (0, 10]. `--dry-run` validates the options, schema version, marker and safety layers 1–4 and writes nothing. `--reset-marker` deletes only the completed-run marker before the skip check (never generated rows). `--finalize-existing` verifies a history that was written by an interrupted run but never marked complete: it removes orphan attempt groups (a group with no attempt is never valid), checks the database ledger/referential invariants and records the marker with the database counts instead of generating a second history. `--plaintext` stores derived sensitive columns in clear text for a lab without a Vault key; it is refused when `NODE_ENV=production` and the safety gate still applies. Per-volume flags (`--merchants`, `--attempts`, …) are a Rust lab addition; any explicit flag makes the whole volume table explicit.

### 3.3 Context and ID factory

`createContext` loads existing references (gateways, versions, rails, routes, credentials, GL accounts, admin users, statement sources), builds a seeded PRNG from `seedKey`, builds the timeline, creates an empty dataset and creates the id factory.

Ids are `<8 hex>-<4 hex>-7<3 hex>-8<3 hex>-<12 hex counter>` where the first 64 bits come from `sha256(namespace, seedKey)`. Two different keys or namespaces therefore never collide while a run stays deterministic. Rows keep unique keys that matter for re-runs (`seed_key` of GL accounts and commission profiles, e-mails, references) namespaced by seed key as well.

`SeedReferences.gatewayStateKeys` maps each gateway code to the attempt-state variables its flows read. Generator 04 writes them into the encrypted `context_ciphertext` of every attempt that reached the gateway (`order_id`, `payment_id`, `payment_uuid`, `transfer_uuid`, `request_id` carry the provider reference; `MerchantReference`, `AmountTrxn` and `SecureHash` carry the real reference, wire amount and a hash). Without them, a seeded in-flight attempt fails the ExpirySweeper/PollWorker inquiry with `URL parameter 'order_id' is missing`.

### 3.4 Timeline

`synthetic_seed/timeline.rs`:

- `build_timeline(now, yearsSpan)` sets `start = now - round(yearsSpan * 12) months` at 08:00 Tripoli and `end = now`;
- `adoptionMultiplier` grows from 1.0 to 8.0 over the span;
- `dayVolumeMultiplier` applies Friday 0.72, Saturday 1.05, salary window 1.35, Ramadan 1.8, Eid al-Adha ten-day 1.5 and the Eid trough 0.55;
- `businessHour` returns a Tripoli hour distribution that shifts Ramadan traffic after iftar and skips the Friday prayer window;
- timestamps are `Africa/Tripoli` wall-clock hours (UTC+2, no DST) stored as `hour - 2` UTC.

Seasonality tables cover 2021–2028.

### 3.5 The nine generators

| Generator | Main outputs |
| :--- | :--- |
| `g01_admin` | 13 platform staff seats and the disabled system drafter; flat authority lists and maker/checker flags from the admin plan; the drafter REUSES the runtime-created row's id (`ensureSystemAutomationUser`, canonical e-mail) instead of generating a second id for the same unique e-mail; velocity rules; AML rules whose `params` keys match the engine. |
| `g02_merchants` | Merchants with a full lifecycle (request → submission → review → proposal → decision → activation → suspension/closure), category profiles, unique phones, IBAN-shaped payout accounts, earlier rejected/expired/withdrawn join requests linked by `resubmission_of_id`, KYB chains (superseded copies, expiry, 30-day notice, duplicate-hash showcase), owners summing to 100 %, wallets + GL accounts, applications, users and identities, tokens, POS terminals for counter categories, merchant credentials, negotiated commission profiles and the historical platform default. National ids are queued for Vault encryption. |
| `g03_gateway` | Later versions next to the baseline LIVE version (ROLLED_BACK, SANDBOX_VERIFIED/DRAFT, PENDING_APPROVAL) with environments, auth, settings and evidence; webhook channels only for baseline versions without one; statement sources; route health DERIVED from the generated attempts (last 30 days). |
| `g04_links_attempts` | Heavy-tailed merchant volumes, category ticket bands, rail popularity, per-rail decline/abandon pressure; links with fee bearer, reuse and expiry; attempts built from engine-valid status paths with monotonic timestamps; pricing mirrored from checkout (`money.rs`); step logs, inbound webhooks, attempt groups; a live tail of in-flight/UNKNOWN/held attempts near `T_NOW`; late successes and SUSPENSE settlements. |
| `g05_ledger` | Confirmation, AML hold/release/void and SUSPENSE postings through the engine templates; AML hold cases; then (last, after every posting) per-shard sequencing: every line is routed with the engine's `routeLine` at its account's `shardCount` (system accounts 16, wallets 1), sequenced gaplessly per (account, shard) in posting order, shard balances/`line_seq`, and one checkpoint per shard at the end of the last complete UTC month. |
| `g06_recon` | Per-source windows fed by the settled attempts (each once); MATCHED lines carry the settled amount and fee; exceptions (mismatch, missing at gateway, missing locally, duplicate) within the operator-case budget; `SETTLEMENT_SWEEP` for platform-cleared matched lines. |
| `g07_disputes_cashouts` | Executed REFUND adjustments with `FULL_REFUND`/`INTERNAL_REFUND` journals and the REFUNDED/PARTIALLY_REFUNDED step; disputes with the reserve journal, drafted CHARGEBACK adjustments and WON/LOST outcomes; cash-outs and manual debits sized so wallets never go negative; manual credits and corrections; open refund requests. |
| `g08_aml_governance` | Onboarding/owner/periodic screenings with matches, screening AML cases, STR reports, approvals bound to real subjects with maker ≠ checker and role flags, notifications from the baseline catalogue, audit rows derived from real events, detail change logs. |
| `g09_operator_cases` | Operator cases from reconciliation exceptions, UNKNOWN/CONFLICT attempts, held/escalated payments, late successes and SUSPENSE settlements; only an UNKNOWN attempt can carry a proposed MARK_* action; maker-checker resolutions. The rows are legacy-shaped (`kind` plus links); the API classifier or `cases backfill` adds the case taxonomy. |

### 3.6 The 56 in-memory collections

`synthetic_seed/dataset.rs` defines 56 arrays:

- Identity and onboarding: `users`, `userIdentities`, `merchants`, `joinRequests`, `kybDocuments`, `beneficialOwners`, `wallets`, `glAccounts`, `applications`, `accessTokens`, `accessTokenIps`, `posTerminals`, `posScreens`, `commissionProfiles`.
- Catalogue and credentials: `credentialSets`, `gatewayVersions`, `gatewayVersionEvidence`, `gatewayEnvironments`, `gatewayAuths`, `gatewaySettings`, `confirmationChannels`, `statementSources`.
- Reference collections loaded from the baseline: `rails`, `railFields`, `railRoutes`, `widgets`, `redirects`, `pollPolicies`.
- Collection flow: `paymentLinks`, `attemptGroups`, `paymentAttempts`, `attemptStepLogs`, `inboundEvents`, `journalEntries`, `journalLines`, `gatewayHealthSamples`, `glAccountShards`.
- Reconciliation: `reconciliationRuns`, `reconciliationItems`, `disputes`, `adjustments`, `cashoutRequests`.
- Risk and governance: `amlScreenings`, `amlScreeningMatches`, `amlCases`, `regulatoryReports`, `operatorCases`, `approvalRequests`, `notifications`, `auditLogs`, `detailChangeLogs`, `velocityRules`, `amlRules`, `reportingRules`, `platformSettings`.

`gl_shard_checkpoints` is generated into a separate `checkpoints` map, not a dataset collection.

### 3.7 Bulk writer

`synthetic_seed/writer.rs` writes the dataset in topological FK order. `WRITE_ORDER` has **48 steps**; after them `gl_account_shards` and `gl_shard_checkpoints` are upserted, so a run writes **50 tables**:

- merchants before users, because users carry `merchant_id`;
- GL accounts before wallets;
- journal entries before attempts, because attempts carry `ledger_entry_id`;
- journal lines after attempts and inbound events;
- disputes and adjustments initially strip their circular references, then link them in a second pass;
- shard rows and checkpoints are written last (the shard step comes right AFTER `journal_lines`; the live checkpoint worker runs while the seeder writes, and a shard whose `line_seq` is ahead of its lines fails its proof and raises a P1 operator case);
- shard rows/checkpoints use chunked `INSERT ... ON CONFLICT DO UPDATE` over `unnest` arrays; journal lines carry `shard_id`/`shard_seq` (>= 1).

Each model is written in 250-row `INSERT … VALUES` chunks with `ON CONFLICT DO NOTHING`, skipping duplicates; shard rows and checkpoints use 2,500-row `unnest` upserts. The writer skips an empty collection. The six read-only reference collections are expected from the baseline blueprint seed. The writer fails loudly if a non-empty collection has no write spec.

`journal_lines` is the exception to chunk-level autocommit: schema 48 added the deferred `journal_entry_balanced` constraint trigger, and a 250-row chunk can end in the middle of a multi-line entry. The writer wraps every `journal_lines` chunk in one transaction so the trigger fires only after all lines of every entry are present; per-chunk commits would raise `JOURNAL_ENTRY_UNBALANCED` (net = the missing half of the straddling entry).

Reference loading is target-plane and emulated-provider scoped: `load_references` filters gateways/versions/environments/rails/routes/credentials/GL accounts/statement sources/channels/state keys to `provider_source='EMULATED_FAKE_RAILS'`, `provider_environment='EMULATOR'`, and reads `system_execution_plane.plane` to select only the matching environment/credential/channel rows. `SeederContext.execution_plane` drives every generated plane-fenced child row (`gateway_environments`, `gateway_auth`, `credential_sets`, `confirmation_channels`, `payment_links`, `payment_attempts`, `access_tokens`); `pick_route` selects only a platform credential for that plane. Without this a Live seed could trip `SANDBOX_FENCE_VIOLATION` or mix credentials.

The writer is not a transaction. A failure partway through leaves the previous chunks committed; the completed-run marker is written only at the end. Re-running the generator on such a database is **not safe**: the id sequence shifts with the wall clock, the new links collide on their unique key while their child attempt groups reference the new ids, and the run fails `attempt_groups_link_id_fkey` (observed 2026-12-14). The seeder now detects rows carrying its deterministic id prefix and refuses a second history unless `--finalize-existing` is set; that path removes orphan attempt groups, verifies the ledger/referential invariants and records the marker from the database counts. A genuinely partial graph still needs a database reset. The `journal_lines` step is the only all-in-one transaction (see the deferred balance trigger above); a custom writer must preserve that property.

**The system drafting principal.** The running core creates the non-human maker `system-drafter@payment-gateway.internal` (`ensureSystemAutomationUser`) as soon as a worker drafts a chargeback, report or ledger alert, and PostgreSQL assigns its UUID. The seeder MUST reuse that id: `runSyntheticSeeder` calls `ensureSystemAutomationUser` before `createContext` (so `loadReferences` sees the row) and `g01_admin` takes the id from the references instead of the id factory. Generating a second id for the same unique e-mail made the `users` chunk skip the row and left approvals violating `approval_requests_maker_user_id_fkey` (found 2026-11-27 on a fresh deploy whose workers booted before step 12). The constants live in `pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL` and `pg_workers::cases`, so DB-free generator tests do not import the env-bound governance module.

### 3.8 Read models and daily balances

The seeder appends `journal_lines` directly; it does not run the posting path. After the bulk write it:

- rebuilds `rm_ledger_daily_balances` once from the journal with `pg_ledger::rebuild_daily_balances` (range `None..None`). Every real posting updates the projection inline in its own transaction, so this is a backfill, not a second projection;
- projects `rm_merchant_daily_stats` and the route daily volumes with `write_read_models`, mirroring `projectAttemptTransition` semantics.

`core-rs ledger rebuild-daily-balances` exposes the same rebuild for repair.

### 3.9 Fake Rails synchronization

`synthetic_seed/sync.rs::fake_rails_bulk_sync` maps attempts and step logs to the Fake Rails schema and posts them in batches of 5,000:

- `POST /portal-api/internal/bulk-seed` with `x-fake-rails-seeder-token` and `x-pg-plane: <target plane>`; HTTP or internal-CA HTTPS (`FAKE_RAILS_CA_CERT_PATH`, fallback `FAKE_RAILS_CONTROL_CA_PATH`) with no redirects, no ambient proxy and an 8 MiB response cap;
- transactions first, then events;
- status mapping from core statuses to Fake Rails statuses (`SUCCEEDED`/`PARTIALLY_REFUNDED`/`DISPUTED` → `PAID`, `REFUNDED` → `REFUNDED`, in-flight and `UNKNOWN` → `INITIATED`/`AWAITING_ACTION`); BLOCKED and never-dispatched attempts are not synced; an `UNKNOWN` attempt gets `inquiry_override_status` = the recorded gateway truth (`PAID` or `FAILED`), so "Inquire now" resolves it;
- provider references, OTP code selection, amounts, timestamps and gateway/rail codes;
- the Live/Sandbox plane header is set so a Live history lands in the Live emulator store.

Fake Rails stores the history in the plane namespace (`x-pg-plane` from the seeding plane) so "Inquire now" on a seeded UNKNOWN attempt, refunds on seeded successes and statement reconciliation return coherent answers. Fake Rails `seeder-handshake` counts transactions for that plane (`WHERE execution_plane = ?`) and returns `executionPlane`; credential issuance/verification also carry the target plane. The sync does not create refunds, disputes or cash-out records in Fake Rails; those remain core-side histories.

### 3.10 KYB and reconciliation-statement enrichment

`synthetic_seed/enrich.rs` runs after the bulk write and adds data the synchronous generators cannot produce:

- generates a tiny valid PDF preview per KYB document, encrypts it with the Vault and uploads it to the shared object vault (`KYB_DOCUMENTS`), binding the object;
- sets `originalFileName`/`uploadedById` where missing;
- creates missing required documents for ACTIVE merchants according to `readRequiredDocuments`;
- creates owner `OWNER_ID` documents for active beneficial owners;
- sets `nextKybReviewAt` for ACTIVE merchants that lack one;
- creates periodic revalidation requests and sets those merchants to `KYB PENDING`;
- stages synthetic reconciliation statement CSVs in the vault and binds them to their `reconciliation_runs` rows, so the reconciliation download and parse paths have real files.

Unlike the base generators, this enrichment uses the real Vault and object-storage client. The operator must pass `OBJECT_STORAGE_DAEMON_URL`, the mTLS client certificate/key, the CA, `OBJECT_STORAGE_KEK_KEYRING` and `OBJECT_STORAGE_ACTIVE_KEK_VERSION`. If those are omitted the client falls back to the local `/tmp/pg-object-storage-dev` filesystem store, the blobs are sealed with a different KEK, and a later backup/restore drill fails its object-storage decryption check even though the database write succeeded. The verified local COMPACT run with the daemon environment produced 616 ACTIVE blobs and a passing object-storage drill (616/616 restored, 10/10 samples).

### 3.11 Completed-run registry

`synthetic_seed/registry.rs` stores a `PlatformSetting`:

- scope `SYNTHETIC_SEED`;
- key `synthetic.seed.completed:<seedKey>`;
- value includes seed key, namespace, profile, years span, completion time and optional attempt/journal/drift counts.

`runSyntheticSeeder` checks `find_completed_seed_run` before the safety gate. A completed key is skipped with a message. `find_other_completed_seed_run` also skips, with an explanatory message, when a completed run exists under a *different* key in the same namespace: generated rows carry key-independent unique values (e-mails), so a second history cannot be layered. Keep the existing key or reset the database to reseed. A failed or interrupted run never writes the marker; a retry detects the existing rows and either refuses (default) or runs the `--finalize-existing` recovery path (orphan-group cleanup, database invariants, marker from DB counts). `record_completed_seed_run` upserts version 1.

### 3.12 Post-seed audit

`synthetic_seed/invariants.rs` + `audit.rs` run `audit_in_memory` on the graph before the write (a violation aborts) and `post_seed_audit` after it, then compares the database with the dataset. Exact money (BigInt scaled by 10^4) is used throughout. It asserts, per rule name:

- **relations**: every foreign key (`FK_EDGES`, 78 edges incl. baseline references) points at an existing row; wallet GL account is the merchant's `MERCHANT_WALLET`; link wallet/application/merchant coherence; unique ids, e-mails, references, idempotency keys, journal `(ref_type, ref_id)`, dispute `(gateway, ref)`;
- **ledger**: every entry balanced, every line > 0 and 4-decimal, system drift exactly 0, lines dated like their entry, nothing in the future; per shard (`shard.seq-gapless`) the sequence `1..line_seq` is present exactly once and `line_seq` = the line count, (`shard.sum`) the shard balance = the signed sum of ALL its lines, (`shard.checkpoint-live`) shard balance = `checkpoint_balance` + the lines after `checkpoint_seq` (checkpointed lines exactly those at or before the cut, a prefix of the sequence, the cut not in the future);
- **settlement math**: wallet credit = `net_merchant_amount`, income credit = commission, fee accrual = gateway fee, MERCHANT_DIRECT never credits a wallet, the credited wallet is the link's wallet;
- **lifecycle**: each attempt's path is made of engine transitions (`lifecycle.rs`), starts at CREATED/BLOCKED, ends at its status, timestamps monotonic and ≤ `T_NOW`, `terminal_at` iff terminal, in-flight attempts still inside their TTL, amounts consistent with the fee-bearer breakdown, settled amount only on settled statuses, ledger entry only on settled attempts and unique;
- **links**: `confirmed_count`/`active_locked_count` equal the attempts, no slot overflow, COMPLETED exactly when full, no stale PENDING, attempt-group success counts;
- **governance**: maker ≠ checker, maker `is_maker`, checker `is_checker`, decided approvals have a checker, pending ones none; adjustments executed iff journaled, refunds ≤ charge, REFUNDED iff refunds sum to the charge, dispute ↔ adjustment bidirectional and consistent with status, cash-outs linked, wallets never below `-negative_balance_ceiling` at any instant, reconciliation stats and windows;
- **time**: no `created_at` after `T_NOW`, `updated_at ≥ created_at` everywhere;
- **volumes**: every profile field equals the generated count when feasible; business-hour share, negative wallets and volume ratios are reported as metrics;
- **operator cases**: the case audit (evidence, backlinks, maker-checker, SLA timestamps, duplicates).

After the write, `post_seed_audit` asserts that the database row counts of attempts, journal entries, journal lines, links, merchants, adjustments and disputes equal the dataset (a skipped duplicate is a failure) and that the SQL ledger drift and unbalanced-entry count are zero.

### 3.13 Execution flow

`synthetic_seed/runner.rs`:

1. load config;
2. `ensureSchemaVersion()`;
3. skip when the seed key (or another key in the namespace) already completed;
4. run the verified safety gate (attestation policy context, DB plane flags) and print Fake Rails plane health;
5. resolve the runtime system-automation principal, then load references and reject empty gateways/rails;
6. run the generators in order: admin → merchants → gateway → links/attempts → route health → ledger → reconciliation → disputes/cash-outs/adjustments → AML/governance → operator cases → checkpoints (every posting is final before the shard balances are computed);
7. run the in-memory audit and fail on any violation;
8. encrypt every pending sensitive column with the Vault (or plaintext with `--plaintext`), then bulk-write;
9. rebuild the daily-balance projection, project the `rm_*` read models, attach reconciliation statements, enrich KYB documents;
10. sync transactions/events to Fake Rails;
11. run the post-seed audit (database/dataset equality + SQL drift) and fail on any violation;
12. record the completed run.

The console summary reports profile, span, phase timings, rows written, KYB/statement enrichment counts, Fake Rails sync counts and final attempts/journal lines/drift.

## 4. Contracts and invariants

- The seeder must never run unless a non-production signed testing-server attestation is verified through `CoreConfig`, the database execution plane matches `EXECUTION_PLANE` (and Live has `allow_fake_rails=true`), Fake Rails is enabled with a public URL, every emulated gateway host is allowed and the plane-checked live handshake succeeds. Legacy `IS_TEST_SERVER` is only a deploy/config alias outside production.
- The seeder requires the baseline seed (platform reference data, GL accounts, statement sources, settings) and an emulated provider baseline: `seed testing-live-providers` (20 emulator families on an attested non-production testing-server Live database via explicit opt-in) or `seed sandbox-providers` (20 emulator families on Sandbox), or equivalent admin-configured emulated providers. Empty/emulated-missing gateways or rails abort before writes.
- The dataset must be deterministic for a given `seedKey`, profile and current time. The PRNG and the chronological clock are seeded from the key.
- The generated ledger must satisfy `SUM(DEBIT) = SUM(CREDIT)` per entry and system-wide, exactly.
- Every SUCCEEDED attempt must have a journal entry; attempts in flight must match each link's `active_locked_count`.
- Every non-MATCHED reconciliation item must have a candidate operator case.
- Maker-checker approvals must have `makerUserId <> checkerUserId`, an `is_maker` maker and an `is_checker` checker.
- The full invariant list of section 3.12 holds before any row is written and again after the write.
- All linked evidence (attempt, reconciliation item, confirmation channel, inbound event) must exist and be consistent.
- The completed-run marker is written only after the post-seed audit passes.
- Re-running the same seed key is a no-op. Ids and unique keys are namespaced by seed key; a different key adds a parallel history and fails loudly on a non-empty database.
- `--dry-run` writes nothing; `--reset-marker` never deletes generated rows.

## 5. Data / API / config / deployment surface

### Commands

```bash
backend-rs/target/release/core-rs seed testing-live-providers
core-rs seed synthetic --profile COMPACT --seed-key lab-1
core-rs seed synthetic --dry-run
core-rs seed synthetic --seed-key lab-1 --reset-marker
core-rs ledger rebuild-daily-balances
```

The deploy engine runs the same command with environment-derived options.

### Environment

| Key | Purpose |
| :--- | :--- |
| `TESTING_SERVER` | Must be `true` (non-production designation; canonical key) |
| `DEPLOYMENT_ENV` / `ENVIRONMENT` | Non-production deployment profile; production is always refused (legacy `IS_TEST_SERVER` alias only outside production) |
| `FAKE_RAILS_ENABLED` | Must be `true` |
| `FAKE_RAILS_PUBLIC_BASE_URL` | Public emulator base URL |
| `IS_TEST_SERVER` | Deprecated non-production alias; `FAKE_RAILS_ALLOW_IN_PRODUCTION` is ignored |
| `FAKE_RAILS_ALLOWED_HOSTS` | Comma-separated allowed emulator hosts |
| `FAKE_RAILS_SEEDER_TOKEN` | Shared handshake/bulk-seed token |
| `SYNTHETIC_SEED_PROFILE` | `COMPACT`, `STANDARD`, `STRESS`; an unknown value is a typed error |
| `SYNTHETIC_SEED_KEY` | Completed-run key and PRNG seed |
| `SYNTHETIC_DATA_NAMESPACE` | Namespace used in ids/e-mails/references (default `synthv1`) |
| `SYNTHETIC_SEED_YEARS_SPAN` / `SYNTHETIC_YEARS_SPAN` | Timeline span |
| `SYNTHETIC_SEED_VERBOSE` | Prints per-model written counts |
| `SEED_PLAINTEXT_SECRETS` / `SYNTHETIC_SEED_PLAINTEXT` | Development-only plaintext sensitive columns |
| `SYNTHETIC_SEED_DB_TESTS` | Opts the live COMPACT fixture test in |
| `KMS_MASTER_KEY` / `OBJECT_STORAGE_KEK_KEYRING` | Vault and object-vault keys for enrichment |

### Deploy surface

`pg-deploy-config`/`pg-deploy-plan` define `RUN_SYNTHETIC_HISTORY_SEED`, `SYNTHETIC_SEED_PROFILE`, `SYNTHETIC_SEED_KEY`, `SYNTHETIC_YEARS_SPAN` and `SEED_TESTING_LIVE_EMULATORS`, with validation that the synthetic run requires non-production `TESTING_SERVER=true`, shared policy allowance and Fake Rails enabled (production is always refused; no production override). `seed.testing_live_emulators` defaults false; setting it in production fails `TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`, and without a testing server fails `TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`. `pgctl up` Stage 13a runs the Sandbox provider seed, Stage 13b runs `seed testing-live-providers` when the flag is enabled, and Stage 13c runs `seed synthetic` after Nginx/provider bootstrap; the deploy config declares the flags in `run_fingerprint`. The historical one-hour deploy timeout and “last lines” logging were part of the retired TypeScript deploy engine.

### Fake Rails endpoints

- `POST /portal-api/internal/seeder-handshake`
- `POST /portal-api/internal/bulk-seed`

Both require the seeder token and are implemented in `fake-rails-rs`.

## 6. Operational usage

- Provision a test server, install Fake Rails (dedicated PostgreSQL store via the deploy or launcher), run the baseline seed; `pgctl up` provisions `seed sandbox-providers` on the Sandbox database and, with explicit `SEED_TESTING_LIVE_EMULATORS=true` (or `pgctl up --with-testing-live-emulator`) on an attested non-production testing server, runs `seed testing-live-providers` against the Live database (20 emulator families each). Manual operators can run the same commands directly.
- Set `TESTING_SERVER=true` on a non-production deployment, `FAKE_RAILS_ENABLED=true`, `FAKE_RAILS_PUBLIC_BASE_URL`, `FAKE_RAILS_ALLOWED_HOSTS`, a strong `FAKE_RAILS_SEEDER_TOKEN` and the `SYNTHETIC_*` controls; the synthetic run needs `RUN_SYNTHETIC_HISTORY_SEED=true` and, for a fresh Live testing server, `SEED_TESTING_LIVE_EMULATORS=true`.
- Choose `COMPACT` for a laptop, `STANDARD` for a shared test host and `STRESS` only with enough disk, memory and time. The deploy step allows up to one hour.
- Use a new `SYNTHETIC_SEED_KEY` for every intentionally distinct history. Reusing a key is a no-op; changing the key does not clean the previous synthetic rows.
- Run `core-rs seed synthetic` (or the deploy). Watch the phase timings and the final audit line. A nonzero drift, unbalanced entries, succeeded-without-ledger count or slot violation aborts before the completion marker.
- If Fake Rails sync or the object-storage enrichment fails after the database write, fix the dependency and rerun with `--finalize-existing` (or set `SYNTHETIC_SEED_FINALIZE_EXISTING=true` in the deployment document). The graph is already written; the seeder verifies it, removes any orphan attempt groups left by a retry, and records the marker. Without that flag it refuses to layer a second history.
- To rebuild cleanly, recreate the database and rerun the baseline seed, the Sandbox provider/bootstrap stage (`seed sandbox-providers` on the Sandbox DB or normal admin configuration on a testing-server Live DB) and the synthetic seeder. Deleting only the marker is not a clean rebuild because the old synthetic rows remain.
- The deploy `orchestrate.rs` Stage 13a/13b/13c and both local launchers seed Sandbox providers always and Live testing emulators only behind the explicit attestation-gated flag; fake-rails control/handshake/sync carry the target plane. `pgctl verify` requires the 20-family Sandbox seed and either zero Live emulated rows or, when enabled, 20 Live families/routes/LIVE credentials.
- Do not run the seeder against a production database or a non-Fake-Rails gateway set.
- To give the Sandbox plane a copy of operator-customised reference data, use `pgctl sandbox sync` (Live → Sandbox, audited and plane-fenced). The seeder is for synthetic operational history, not for copying live reference configuration.

## 7. Status and deviations

### Implemented

- Five-layer safety gate with verified attestation policy context, DB execution-plane/flag check and plane-checked live Fake Rails handshake (HTTP or internal-CA HTTPS).
- Three profiles, a deterministic PRNG and a multi-year Tripoli timeline.
- Nine generators covering admin/staff, merchant/onboarding, gateway lifecycle, links/attempts, ledger/checkpoints, reconciliation, disputes/cash-outs/adjustments, AML/governance and operator cases.
- 56 in-memory collections and a 48-step topological writer plus two projection tables.
- Daily-balance rebuild and `rm_*` read-model projection.
- Fake Rails transaction/event synchronization in 5,000-row batches.
- Vault/object-storage KYB and reconciliation-statement enrichment.
- Completed-run registry in `platform_settings`.
- In-memory and post-seed invariant audits.
- CLI with dry-run, reset-marker, finalize-existing, plaintext, skip-sync and lab volume overrides.
- Deploy config import (profile/key/span flags, `seed.testing_live_emulators`/`SEED_TESTING_LIVE_EMULATORS`) and safety validation; Stage 13b Live provider bootstrap and Stage 13c synthetic ordering.
- Live COMPACT and STANDARD runs (STANDARD: 1.4M rows, 119k attempts, 535k journal lines, drift 0).

### Partial

- Collection coverage: 48 write steps plus two upserted projection tables; the six reference collections come from the baseline.
- Notifications use the baseline catalogue codes only where a template for the channel/language exists; the seeder creates no templates.
- Safety: the gate checks the declared test flag and gateway hosts, not the database host or existing data.
- Baseline versions are not backdated.
- The live COMPACT fixture test is opt-in; CI without `SYNTHETIC_SEED_DB_TESTS` exercises only the DB-free path.

### Known bugs / risks

- The bulk writer is not transactional. An interrupted run leaves partial rows; the retry skips duplicates and the post-seed audit fails loudly instead of passing silently.
- The seeder does not clear previously seeded rows. A rebuild requires a database reset.
- Seeding is not idempotent across seed keys: ids are namespaced by key but e-mails, phones and similar unique values derive from the index and namespace. A second key on a non-empty database fails the post-seed audit and leaves partial rows.
- Engine observations found while mirroring rules (the seeder works around them; not changed here): INTERNAL rails with a payer surcharge cannot balance; AML release books no gateway fee accrual; the ledger resolver credits the merchant's first wallet; the refund commission split is not rounded to 4 decimals; the guard writes BLOCKED attempts with the real bearer's amounts; settlement sweeps dedupe by batch reference.
- The object-storage enrichment needs a Vault key and a reachable vault; without them the run fails after the database write (the rows remain and the marker is absent, so a retry after fixing the client is possible).

## 8. Verification and tests

Relevant test files:

- `backend-rs/bins/core-rs/src/synthetic_seed/**` — DB-free unit tests over config, ids, PRNG, timeline, money, lifecycle, ledger templates, writer order, invariants and the nine generators; the `db_tests.rs` COMPACT fixture is opt-in and runs the real writer, vault enrichment and audit.
- `backend-rs/bins/core-rs/tests/seed_base_db.rs` — live baseline seed checks.
- `backend-rs/bins/fake-rails-rs/tests/**` — seeder handshake and bulk-seed endpoints.
- The full workspace suite reports 5,301 passed / 3 skipped; the synthetic seeder's DB fixture is one of the skip candidates without `SYNTHETIC_SEED_DB_TESTS`.

Commands:

```bash
cd backend-rs && cargo test -p core-rs synthetic_seed
cd backend-rs && SYNTHETIC_SEED_DB_TESTS=1 DATABASE_URL=... cargo test -p core-rs synthetic_seed::db_tests
cd backend-rs && cargo test -p fake-rails-rs
cd backend-rs && cargo run -p core-rs -- seed synthetic --dry-run
```

## 9. Source references

### Old design sections

- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#executive-summary--architectural-vision`
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#1-pre-flight-safety-gate--fake-rails-dependency-verification`
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#2-chronological-simulation-engine--volume-scaling-profiles`
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#4-two-phase-seeder-execution--fake-rails-bulk-synchronization-pipeline`
- `design/00-process/blueprint-management.md#5-documentation-corrections-backlog`

### Code paths

- `backend-rs/bins/core-rs/src/synthetic_seed/{runner,config,safety,context,dataset,timeline,prng,builders,ids,registry,audit,invariants,enrich,sync,writer,cli}.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/{g01_admin,g02_merchants,g03_gateway,g04_links_attempts,g05_ledger,g06_recon,g07_disputes_cashouts,g08_aml_governance,g09_operator_cases}.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/{ledger,ledger_templates,lifecycle,money,objstore,catalog}.rs`
- `backend-rs/crates/pg-ledger/src/projection.rs`
- `backend-rs/bins/core-rs/src/seed/**`
- `backend-rs/bins/fake-rails-rs/src/**`
- `backend-rs/crates/pg-deploy-config/src/**`, `backend-rs/crates/pg-deploy-plan/src/**`

### Generated appendices

- `project-design/appendices/schema-catalog.md` — models targeted by the seeder
- `project-design/appendices/env-and-config-matrix.md` — synthetic seeder and Fake Rails keys
- `project-design/appendices/test-inventory.md` — seeder test files and skip conditions

## 10. Change history

- 2026-11-03 — Initial canonical extraction. Records the safety gate, profiles, nine generators, 55 collections, 49-model bulk writer, timeline, Fake Rails sync, KYB enrichment, run registry, post-seed audit and the unused volumes/template coverage/ciphertext/authority/deploy mismatch issues.
- 2026-11-04 — Realism rework: engine-template ledger, lifecycle-valid attempts, profile volumes drive generation, Tripoli time, Vault-encrypted columns, approvals bound to real subjects, namespaced ids, derived route health, read models, full invariant suite and DB/dataset equality.
- 2026-11-27 — Fixed the `approval_requests_maker_user_id_fkey` failure on a fresh deploy by reusing the runtime system-drafter id.
- 2026-12-02 — Rewritten for the Rust seeder: `core-rs seed synthetic`, 56 collections / 48 write steps + 2 projection tables, daily-balance rebuild, object-vault statement/KYB enrichment, CLI safety and the opt-in DB fixture. Retired all `core-back/prisma/syntheticSeeder` paths.
- 2026-12-17 — documentation updated for the provider redesign: testing-server naming, Sandbox-only provider seed (`seed sandbox-providers`, 20 emulator families with independent Vault-sealed credentials), dedicated Fake Rails PostgreSQL store, plane-scoped Fake Rails sync; synthetic seeder itself unchanged and still requires the testing-server gate.
- 2026-12-17 (audit remediation verification) — `seed sandbox-providers` verification: `core-rs --lib seed::` pass; fresh PG `seed_base_db` (2) and `seed_sandbox_providers_db` (1) pass covering 20 families, idempotency, credential issue/verify, operator preservation, collision skip, LIVE refusal and base credential safety; `provider-contracts build --check` pass; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored).
- 2026-12-03 — Plane-aware credentials (`credential_sets.env` filtered by `system_execution_plane`) and a single transaction for the `journal_lines` step so the deferred balanced-entry trigger accepts chunk boundaries. Verified a COMPACT run through the real object vault: 14,831 attempts, 62,047 journal lines, 0 drift, 0 unbalanced entries, 616 ACTIVE blobs, Fake Rails sync 14,197 transactions / 37,296 events.

- 2026-12-20 (testing-live emulator & synthetic seed) — `seed testing-live-providers` (alias `testing-live-emulators`) provisions the 20 emulated provider families into an attested non-production testing-server Live database with DB plane/`allow_fake_rails` and runtime attestation guards; `SEED_TESTING_LIVE_EMULATORS`/`--with-testing-live-emulator` validation and deploy Stage 13b/13c ordering; synthetic seeder uses verified `CoreConfig` policy context, DB plane check, strict emulated baseline filtering/pre-flight, plane-scoped generator output, and HTTP/internal-CA HTTPS Fake Rails sync with `x-pg-plane`; Fake Rails handshake counts per plane and returns `executionPlane`. Verified: `pg-deploy-config` 123; `pgctl` 553; `core-rs synthetic_seed` 116 + DB COMPACT fixture; `seed_sandbox_providers_db` 2 (Live testing-server + Sandbox); `fake-rails-rs` handshake/bulk-seed plane tests; `pg-egress` extra-header token/gateway propagation and `pg-flow-engine` emulated-plane selection tests. Local single-host update deployment evidence recorded in `project-design/TRACKER.md`; destructive fresh/`--force-fresh` verification remains pending explicit approval.

## 2026-12-29 — Financial integrity hardening

- `synthetic_seed/{writer,ledger,runner,audit}.rs` now defaults seeded GL accounts to `shard_count = 64`, uses `ON CONFLICT DO NOTHING` (never overwriting live wallet/shard state), refuses non-empty databases and verifies ledger parity in the post-seed audit.
