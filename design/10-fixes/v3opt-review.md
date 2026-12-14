# v3opt content review

Current `master` eede3063; compare a0079c4f → 5da344c4. Source key: **1** 883f175d, **2** 70db3892, **3** 7ebc4520, **4** 32690e5d, **5** 5da344c4. Lines refer to the tip unless prefixed H (current) or B (base). Paths abbreviated under backend-rs, especially bins/core-rs/src/routes. Compared blob IDs, not permissions: 154 different blobs, 31 exact tip matches, 60 still base, 63 divergent. Binary `- -` mode noise excluded.

Hot paths first: `bins/pg-bench/src/load.rs:427,449,484,520,575,589` exercises external token + link creation and public page → initiate → confirm (mixed alternates create and E2E). Repeated tenant setup, auth touches, DB pool waits, rail state serialization and payment writes matter here. Admin/search/list/report requests compete for that pool; worker batches amplify per-row calls, but seeding, maintenance, backups and provisioning are colder. No traffic proportions inferred. All proposed gains unmeasured.

## Shared, storage and measurement

|Source|Verdict|Change and evidence|
|---|---|---|
|1|ALREADY PRESENT|Flow serialization propagates errors instead of sealing `{}` at pg-flow-engine/engine.rs:835,1946,2056. Exact match.|
|1|ALREADY PRESENT|Tenant key/scope and transaction callers: pg-db/rls.rs:43, merchant/tenant.rs:26, commerce_writes.rs:2444, pos_stream.rs:212, report_writes.rs:3504, account_writes.rs:1271, onboarding_writes.rs:2237. Runtime grants migration.sql:1, checksum, history.rs:451, seed/data.rs:94, migrate_pg.rs:117, seed_base_db.rs:199 and approval/evolution fixtures match.|
|1|KEEP|tests/unit/migrations-contracts.test.ts:24 still expects schema 49 as the last directory; default privileges now sorts after it.|
|5|KEEP|core-rs/tests/shell.rs:647 immediately reads a timestamp whose write H auth.rs:756 spawns. Poll with finite retries, retaining assertion and SQL errors.|
|1|ALREADY PRESENT|Backup streaming v3 envelope, compatibility/tests and hashing (backup-daemon-rs/crypto.rs:209,338,373), mirror recovery (catalog.rs:453,610), startup sweep/job recovery (startup.rs:31,95; main.rs:117,262), bounded duplicate WAL hash cache (wal_archive.rs:83,116) match exactly.|
|1|ALREADY PRESENT|PGOS1 stream seal/open and cross-tests pg-objstore/pgos1.rs:239,322,610; blob copy/hash primitive blob_store.rs:237; upload spool/download streaming and dependencies object-storage-daemon-rs/main.rs:304,413,731.|
|1|REJECT|main.rs:519 would reread, hash and copy a spooled PUT; H blob_store.rs:331 already publishes by rename with fallback.|
|1,4|ALREADY PRESENT|Short-term attempt path and comparison test search/providers.rs:482, tests.rs:405; H search.rs:385 already refills six slots and restores order.|
|1,4|REJECT|Removing H providers.rs:475,503,659 recency bound risks walking the full index for absent terms. search.rs:360 marks unrelated explicit scopes partial if any provider becomes unimplemented; H filters scope and access first.|
|1|REJECT|pg-deploy-plan/storage/settings.rs:135–182, render.rs:70, patroni.rs:1062: RAM alone doesn't establish WAL disk headroom, longer recovery tolerance or MultiXact pressure. No justification for global checkpoint, retention or buffer changes.|
|1|ADAPT|pg-bench/load.rs:346,374,392,413: H counts unfinished handles then aborts, racing completion; slow open-loop ticker can outlast stage. Give each task deadline accounting and prioritize deadline, guard against starting overdue work.|
|1|REJECT|load.rs:425 and report.rs:306 still filter whole-second timestamps; extra millisecond field doesn't fix boundaries. report.rs:188,1201 counter/CSV expansion and sampler.rs:116,251 add DB connection/reconnect and attribute a later query to an earlier sample. main.rs:557 incomplete-data check skips stages with <2 samples.|
|1|ADAPT|sampler.rs:297–346: Linux truncates `pg-checkout-edge`; H sampler.rs:235 misses it and forks cat per PID. Take stat parsing, aliases and PID/start-time CPU deltas only for fallback. Preserve cgroups and PSS: replacing both with summed RSS double-counts shared PostgreSQL pages.|
|1|REJECT|tools/benchmark-snapshot.sh:27–45 (including read-only chmod), benchmark-pairs.py:19–75: separate snapshot/runner convention; hashes of input archives don't establish identical DB state or executed binaries. .gitignore:3 report paths unrelated to runtime.|
|1–5|REJECT|ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V3.md:1, V5.md:1, project-design/TRACKER.md and generated catalogs, matrices, inventories, status, blueprints and part edits describe a different combined tree. Regenerate only for accepted changes.|

## Lists, reads and exports

Window verdict applies separately to each listed endpoint: `count(*) OVER ()` requires all matching tuples before LIMIT, potentially spilling wide joined rows. A separate count can use a narrow index and skip joins, and skipped totals should do no work. Empty-offset fallback doesn't cure this. No matching plan/latency evidence justifies a blanket switch.

|Source|Verdict|Change and evidence|
|---|---|---|
|4,5|REJECT|Window helpers pg-db/list_query.rs:657, common.rs:220, admin_aml/list.rs:59, sandbox/support.rs:588; AML screenings/cases/rules/reports admin_aml.rs:576,892,1453,2478 and gateway credentials/gateways/inquiries/rails/routes lists admin_gateways/{credentials:98,gateways:206,inquiries:304,rails:274,route_health:252}.|
|4|REJECT|Commerce apps, links/POS/tokens, merchants, transactions, wallets, audit: admin_commerce/{applications:336,catalog:84,183,328,merchants:566,transactions:315,wallets:304,summaries:668}. E.g. merchants.rs:619 computes even for `include_total=false`. Merchant account cashouts/tokens/credentials/users/POS account.rs:772,927,1134,1428,1673 and applications/links/payments/disputes commerce.rs:688,898,1264,1422; wallets.rs:327 same risk.|
|4|REJECT|Merchant360 changes:144 and lists.rs:315,448,621,768,935,1092,1244,1350; H transactions counts bare attempts, wallet sums already page-batched. Ledger audit:238, journal:199; admin_system jobs/outboxes/notifications/templates system.rs:237–811, users:208, storage objects/logs:521,910.|
|4|REJECT|Operations approvals:541,576, disputes:235, finance:324,666, incidents:289,432, onboarding:402,433,1356,1397, operator_cases:802, reconciliation:168,339,414,466,539. Incident cursors even retain the separate count. Extras exports gateways:241,535,930 and platform:85, support:174; sandbox admin:367,937 and merchant:762,1717,2057,2491,2901,3177. Same full-window cost before caps.|
|2|ALREADY PRESENT|AML group summaries and export admin_aml.rs:660,724,1003,1616,2897; commerce join/approval enrichment merchants.rs:464,498; merchant overview wallets.rs:803; platform user/settings/support summaries platform.rs:162,446,521; inquiry and pricing summaries inquiries.rs:322, pricing.rs:113,259.|
|4|ALREADY PRESENT|AML report schema detail admin_aml.rs:1892 matches current implementation.|
|1,2|ALREADY PRESENT|Batched role enrichment pg-gov-exec/access_roles.rs:887, admin_system/users.rs:641; jobs summary system.rs:37, settings.rs:129; journal summary journal.rs:68; merchant360 export count/portfolio merchant_exports.rs:76,149, balance stats.rs:40.|
|1,2|ALREADY PRESENT|Operations approvals hydration and totals approvals.rs:439,639, attempts:142, disputes:280, finance:374,703, onboarding:500,1487. Sandbox admin:118,829; merchant:307,973,1646,2788,3125 and support:303 already batch balances and group counts.|
|1,4|REJECT|approvals.rs:469 drops H canonical UUID key; uppercase stored IDs miss lowercase hydration map.|
|4|KEEP|admin_commerce/merchants.rs:784: identical predicates, one UUID, one snapshot and one fewer pool round trip inside existing financial gate.|
|4|REJECT|applications.rs:468 correlated CIDR aggregation replaces an already batched page lookup. wallets.rs:386,503 inner GL join can hide a missing account; lateral sums replace set-based live balances. summaries.rs:223 folds currencies into JSON for marginal savings.|
|4|KEEP|admin_commerce/summaries.rs:372: uncorrelated CIDR count uses the same snapshot as token counters with no join multiplication, one fewer query and less code.|
|2|ALREADY PRESENT|H admin_gateways/route_health.rs:301 already groups effective health and counts pairs in SQL.|
|4|KEEP|admin_extras/gateways.rs:1021 → admin_gateways/route_health.rs:296: share existing grouped health summary. H extras:971–1023 fetches all routes, formats/reparses times, transfers distinct pairs and recounts; grouped SQL has same unexpired override rule and output.|
|2|REJECT|extras/gateways.rs:1232 removes H:1248 per-route lateral limit, pulling entire sample history. H already batches it.|
|4|REJECT|gateways.rs:304,625,1063 and admin_gateways/rails.rs:346 tagged UNIONs retain repeated scans and add decoding for small catalogs.|
|4|ADAPT|admin_gateways/route_health.rs:456: collapse 2–3 dependent lookups into route read, retaining H:477 missing-parent server error with LEFT joins and non-null label decoding.|
|4|REJECT|admin_gateways/gateways.rs:377 padded child UNION lacks outer order. versions.rs:63,210 fans out nine then five pool reads, adds UUID defaulting; H already batches children.|
|2,4|REJECT|admin_ledger/finance.rs:165–294 replaces grouped profitability with repeated time-range scans; liquidity:472 adds query complexity to grouped balances. audit.rs:478 tagged UNION still scans for each metric. H already aggregates.|
|4|REJECT|admin_merchant360/merchant_exports.rs:308 reads AML and finance even without flags and mixes `$1::text` with UUID comparisons. stats.rs:76 JSON roundtrip/defaults weaken typed money decoding.|
|4|REJECT|admin_operations/finance.rs:470,778 lateral approval/balance work and onboarding.rs:598,1238 padded matches/cases/duplicate unions couple unrelated optional records and depend on ordering inside UNION arms. reconciliation.rs:593 defaults decoding errors to zero.|
|2,4|REJECT|admin_system/dashboard.rs:29 and storage.rs:373 combine already grouped reads with mixed-type tags/JSON (missing scalar becomes zero); helpers.rs:464 removal loses tested health logic. system.rs:100 repeats last-scaling sort three times with ambiguous ties. users.rs:664 and storage.rs:840 padded histories lack final ordering. settings.rs:45 correlates PLATFORM secret metadata without matching outer scope; :268 probes every historical version for latest-only output.|
|2,4|REJECT|sandbox/admin.rs:234,560 and merchant.rs:455,608,1325,1841,1986,2378: additional count folding/UNION dispatch over already aggregated or scoped sandbox reads; cold path, no evidence justifying larger queries.|
|1,2,4,5|REJECT|Bulk fixture/test overlays (admin_aml/tests:1098, admin_commerce/db_tests:66, admin_gateways/tests:54, admin_merchant360/db_tests:826, admin_operations/tests:235, admin_system.rs:430, core-rs/tests/admin_ledger:816, merchant.rs:1421, sandbox/tests:352, search/tests:405). Many cover rejected shapes or overwrite current assertions; retain H coverage and test each selected behavior directly.|

## Writes, maintenance and workers

|Source|Verdict|Change and evidence|
|---|---|---|
|4|ADAPT|admin_extras/writes.rs:1632 push active-lock exclusion before LIMIT 100. H:1645 issues up to 100 separate counts; a page of locked entries can starve eligible objects.|
|4|REJECT|writes.rs:1625,1663 combined FOR UPDATE + count: at READ COMMITTED the statement snapshot can predate a wait on a binder that commits a new child lock. Keep H:1657–1671 lock then fresh statement.|
|4,5|REJECT|writes.rs:1771,1833 whole-bucket map grows with every registered object and becomes stale before deletion. :2146 batch reconciliation holds more locks, stamps from batch IDs rather than released rows, and changes rollback scope. Reject dependent admin_extras/tests.rs:338.|
|4|ADAPT|pg-workers/platform_workers/object_storage.rs:506,781 CLEAN eligibility in UPDATE closes rejected/purged state race and saves a read. H:499 only guards GC claim after pre-read. Retain promotion/holder recheck and infected guards. Not a substitute for serializing independent holder changes.|
|4|ADAPT|admin_writes/finance.rs:1930,2053 bind already locks and selects activation/retention at H:1940. Reuse row; aggregate max floor with EXISTS in UPDATE rather than reload, count and fetch every floor. Preserve policy, claim and AV gates.|
|4|REJECT|finance.rs:2130 release CTE computes grace (including unchecked Duration arithmetic) even with other holders and doesn't serialize concurrent releases; :4656 delete_asset loses H:4665 transaction/row lock. Tests :5182+ touch existing records and restore manually.|
|4|ADAPT|admin_evolution.rs:404,502,528 repeatedly called from H:615,661,766,1354 etc. Batch bounded built-ins, workers and flags with same conflict actions; preserve JSON null and deterministic upsert order.|
|4|REJECT|admin_evolution.rs:470 legacy copy then bulk delete on pool still non-atomic, widening stale-copy risk. :2608 dynamic sandbox counts switch per-table `.unwrap_or(0)` to failure of entire sync.|
|4|ALREADY PRESENT|H admin_writes/aml.rs:6421 already does one key lookup under advisory lock with HashMap.|
|5|ADAPT|aml.rs:6525–6557 batch binding inserts even on already-seeded calls; accumulate resolved IDs in current loop.|
|5|REJECT|aml.rs:6445 missing-schema rewrite: cold, replaces hash lookups with repeated linear searches.|
|4|REJECT|admin_writes/catalog.rs:3703,5053,6994,7360 dry run, rollback, active/live resolution and probe save at most one lookup on control paths; fallback LIVE work even with valid active, nullable target number defaults, probe fetches version even without credentials.|
|5|REJECT|catalog.rs:1408 clone and :2989 flows materialize multiple trees and remap JSON defaults. :2532,3132 crypto/channels duplicate field mappings, change null/default handling. :3340,3444 rules/maps still autocommit DELETE before batch insert (one invalid row loses entire set). :5694 field casts and spec_importer.rs:640,694 steps/fields add parallel handwritten schemas for rare imports, no established null/decimal parity.|
|4|REJECT|admin_writes/ops.rs:1767,1832,1850,3547,5198 and merchant/onboarding_writes.rs:4439 DISTINCT ON across all versions doesn't disambiguate equal versions across scopes; no evidence worth touching four-eyes selection. ops.rs:1886 readiness mixes documents/owners and optional screening/approval; :2059 duplicate hashes combine unlike records and query empty arms.|
|5|REJECT|ops.rs:6761,6886 bulk state/assignment still trusts pre-transaction eligibility (H:6670); a concurrent resolution can be overwritten and audited from stale state. No guarded RETURNING.|
|5|REJECT|admin_writes/settings.rs:778,800,1126,2868 changes key source, duplicates secret insertion SQL and snapshots versions before all writes (repeated key/scope may reuse version; JSON null becomes SQL NULL). Don't undo H SMTP changes outside range.|
|1,4|ALREADY PRESENT|H merchant/account_writes.rs:1246 batches token IPs with order/empty test :4808. No need for type spelling or fixture overlay.|
|4|KEEP|merchant/auth_writes.rs:2090 replaces 16 inserts per auth seed with one; admin_writes/merchants.rs:4422,4491,4699 batches 6 lifecycle or 20 KYB templates; merchant/onboarding_writes.rs:3034 batches 20. Same static tuples, classification, nullable subjects and natural-key conflict handling.|
|4|REJECT|auth_writes.rs:4740 invitation only two languages; JSON overhead and mapping for one rare saved call.|
|5|REJECT|auth_writes.rs:1157,1734,1776,2676,2740,4506 and admin_writes/users.rs:1715,1850 reconstruct key resolver per request; no demonstrated live key mismatch. Password notice shares a nonce and changes partial failure. KYB ops.rs:5427 and onboarding_writes.rs:3112 silently lose both channels on one failed insert.|
|5|REJECT|sandbox/writes.rs:3943 already transactional, handful of test deliveries; duplicates serialized bodies in memory.|
|4|KEEP|pg-gov-exec/support.rs:664,749 six static lifecycle inserts → one on caller's connection. pg-workers/notices.rs:298–346 batch definition templates per invocation (not per process). Empty input stays no-op.|
|4|REJECT|notices.rs:350–387 cache records success before caller commit; rollback or other database can suppress necessary inserts. :214, lifecycle_workers/mod.rs:304 tick caches reuse removed staff or stale addresses across transactions. Reject plumbing in deadline.rs:316, expiry_notice.rs:200, kyb_scan.rs:659, regulatory_report.rs:327, compliance_workers/common.rs:350, expiry_housekeeping.rs:347, join_request_expiry.rs:135, worker_ports/monitoring.rs:1561.|
|4|ADAPT|compliance_workers/notify.rs:147,197 always loads active admin after merchant. LEFT LATERAL saves one call, keeps missing-admin fallback. Use fallible decoding rather than new Row::get panic sites.|
|4|REJECT|notices.rs:417,478 generic path adds unnecessary admin lookup for an explicit user. :544,682 and compliance_workers/notify.rs:241 batch channel writes change partial delivery on nontransactional connections, duplicate payloads, and recordset JSON null is SQL NULL. lifecycle_workers/mod.rs:426 hardcodes channels, language and event construction separately from queue_notice.|
|4|REJECT|lifecycle_workers/mod.rs:360 and expiry_notice.rs:276 silent higher token stages save only one insert at D1 for default 30/7/1; new helper and allocations per token. compliance_workers/kyb_expiry.rs:115,331 merges two bounded scans for one call per tick but preloads second window before first drains, no final order.|
|4|REJECT|pg-workers/tests/db_workers.rs:80+, pg-gov-exec/tests/lifecycle_templates.rs:40 and embedded seed/cache fixtures: avoid cache assumptions, ambient DB fallback, skips and destructive fixture setup. Verify on isolated data instead.|
|1|REJECT|pg-bench/report.rs:1281 new backup/storage tier labels break report grouping without fixing measurement.|
|4,5|REJECT|Test-only visibility increases outside selected interfaces (e.g. catalog.rs:5053, ops.rs:6717, auth_writes.rs:2030). admin_commerce/db_tests.rs:921 `access_tokens_summary_matches_direct_counts` assumes exactly one global restricted token and CIDR; compare against isolated fixture counts instead.|

## Handoff

The 19 changes span tests, admin/merchant routes, governance, workers and measurement. `design/v3opt-plan.md` contains one ordered patch set per change. All 21 diff blocks applied in order to disposable copies of 20 current files; Rust 2021 formatting/parsing and the embedded fallback sampler shell fixture passed. Build, tests, clippy and benchmark baselines belong to the implementer before editing. Source key 3 has documentation/generated changes only.
