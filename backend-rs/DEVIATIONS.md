# Deviations from the TypeScript specification

Every intentional difference from the TS code or from `design/14-rust-port/**` is recorded here.
Format from chapter 9 §2. Track P changes never alter observable behaviour; entries below are
build-environment or internal-representation choices.

## DEV-001 RustCrypto instead of aws-lc-rs
- Date / task: 2026-11-28 / P0-T01
- TS source: `core-back/engine/crypto/{Vault,CryptoEngine}.ts`
- What TS does: uses Node's OpenSSL bindings.
- What the plan said: `aws-lc-rs` 1.19 for SHA/HMAC/HKDF/AES-GCM.
- What Rust does: `sha2` 0.11, `hmac` 0.13, `hkdf` 0.13, `aes-gcm` 0.11, `subtle`, `rand`.
- Item / approval: build environment has no cmake, NASM or clang, so `aws-lc-sys` cannot build.
  Algorithms, key sizes, AAD and wire formats are unchanged and covered by golden tests.

## DEV-002 reqwest with `rustls-no-provider` + ring
- Date / task: 2026-11-28 / P1-T02
- TS source: `deploy/object-storage-daemon/src/shared/blobStore.ts` (node:https)
- What the plan said: `reqwest` 0.13 with rustls.
- What Rust does: `rustls-no-provider`; `pg-mtls::install_crypto_provider` installs the ring
  provider once per process before any TLS config or client is built. TLS 1.3 only.
- Item / approval: same build constraint as DEV-001. `rustls` is pinned with
  `default-features = false, features = ["std", "ring"]`.

## DEV-003 Daemon CN authorization happens in the HTTP handler, not on a raw TLS front
- Date / task: 2026-11-28 / P1-T03
- TS source: `deploy/object-storage-daemon/src/server.ts:274-305`
- What TS does: the `node:tls` front checks CN and writes a raw `HTTP/1.1 403` before bridging to
  the inner HTTP server.
- What Rust does: rustls requires and verifies the client certificate during the handshake
  (`WebPkiClientVerifier`), then the single catch-all handler reads `PeerCertDer`, extracts
  CN/SANs and returns HTTP 403 with the same daemon body
  `{"error":{"code":"forbidden","message":"client certificate is not authorized"}}`.
- Item / approval: n/a — observable status and body are the same; the request is never routed.
  Revisit if a future test requires the raw pre-HTTP response.

## DEV-004 Unknown paths now use Express's 404
- Date / task: 2026-11-28 / P0/P1; rewritten 2026-11-29
- TS source: `core-back/api/**`, edges, fake rails, backup daemon.
- What the plan said: each route registered through the policy macro.
- What Rust does: `tools/parity/status.json` reports 1,154 ported and 0 deferred routes with none
  scaffold or todo. Every core route is registered through `pg_http::policy::Policy` (the edges use
  their own route tables). A path outside the inventory answers the same `404 Cannot <METHOD>
  <path>` page as Express; the old prefix-based `501 NOT_IMPLEMENTED_ROUTE` fallback was removed.
- Item / approval: n/a — parity restored; the fallback no longer distinguishes a prefix.

## DEV-005 `SslMode` wrapper in `pg-db`
- Date / task: 2026-11-28 / P3-T01
- TS source: `deploy/lib/configSchema.ts:883-928`
- What Rust does: parses `sslmode=no-verify` into its own `SslMode::Require` enum because sqlx's
  `PgSslMode` implements neither `PartialEq` nor `Eq`. `connect_options()` maps it to sqlx.
- Item / approval: n/a — representation only; the URL semantics are unchanged and tested.

## DEV-006 `pg-workers` registers all 28 workers
- Date / task: 2026-11-28 / P6-T01; rewritten 2026-11-30
- What Rust does: the runtime registers all 28 `productionRuntime.ts` worker classes: the 17 base
  names (including `AuditShipperWorker`), six compliance workers and six lifecycle registrations,
  with `AuditShipperWorker` shared by the base and lifecycle lists. The credential verifier,
  credential-aware route-health probe and the backup/object-storage/communication/certificate/
  KYB-backlog monitor adapters are wired in `worker_ports::{credentials,monitoring}`.
- Item / approval: n/a — the worker registration count is tracked in `PARITY.md`.

## DEV-007 Ledger scenarios are 18, not 17
- Date / task: 2026-11-28 / P5-T04
- TS source: `core-back/engine/ledger/LedgerPoster.ts:204-222`
- What the design text says: 17 scenarios in `03-ledger.md` §3.3.
- What Rust does: copies the 18 names from the TS code (the design's 17 plus `SUSPENSE_REFUND`).
- Item / approval: n/a — the TS code is the Track P specification (master rule 1).

## DEV-008 Shard repair preview hash is FNV-1a, not SHA-256
- Date / task: 2026-11-28 / P6-T06
- TS source: `core-back/engine/ledger/ShardRepair.ts`
- What Rust does: `pg-domain-ledger::plan_shard_repair` returns `plan_hash` as
  `fnv1a32:<8 hex>` over the canonical plan string. It is the preview↔apply change detector and
  never crosses the API as a security digest. The SQL/API layer uses the TypeScript SHA-256 plan
  hash from `pg-ledger::repair::plan_shard_repair`, which shares the same canonical JSON.
- Item / approval: n/a — internal representation; the approval binding is SHA-256 in `pg-ledger`.
- UPDATE (2026-11-29): the SQL adapter landed. `crates/pg-ledger/src/repair.rs` computes the
  64-hex SHA-256 plan hash and its test pins the TypeScript canonical JSON.

## DEV-009 Ledger pure planner receives a reduced repair input
- Date / task: 2026-11-28 / P6-T06
- TS source: `core-back/engine/ledger/ShardRepair.ts`
- What Rust does: `pg-domain-ledger::plan_shard_repair(journal_sum, journal_max_seq, shard_balance,
  shard_line_seq, baseline_seq)` decides RECOMPUTE vs REBASELINE from those facts. The TS planner also
  sees the checkpoint state, an unproven checkpoint and the full sequence list (to detect a duplicated
  middle number); the SQL planner does that.
- Item / approval: n/a — the pure crate stays reduced; `pg-ledger::repair::plan_shard_repair` reads
  `DeepRow` (checkpoint, distinct sequence count, max sequence) from the database and makes the full
  decision.
- UPDATE (2026-11-29): the P6-T06 adapter landed with the checkpoint and duplicate-sequence checks;
  the reduced signature is no longer an observable gap.

## DEV-010 Idempotency-Key POSTs do not widen the attempt budget
- Date / task: 2026-11-28 / P2-T01; rewritten 2026-11-29
- TS source: `{admin,merchant,checkout}-back/lib/coreInternalClient.ts` (`retryAttemptsFor`)
- What TS does: `retryAttemptsFor` returns 1 attempt for POST even with an `Idempotency-Key`, so a
  mutation is never replayed after send.
- What Rust does: `RetryPolicy::attempts_for` keeps that rule and `attempts_for_request` (used by
  `AttemptLoop`) explicitly ignores the key, because core still has no replay store (`GAP-034`). A
  caller that knows its request is safe opts in with `retry_idempotent: Some(true)`.
- Item / approval: n/a — the earlier two-attempt proposal was withdrawn; the wire now matches TS.

## DEV-011 Transport failure classification inspects the reqwest source chain
- Date / task: 2026-11-28 / P2-T01
- TS source: the edges' `classifyCoreError`
- What Rust does: `reqwest` collapses DNS/refused/reset/TLS into `is_connect()`, so
  `TransportFailure::from_reqwest` inspects the source-chain text and maps an unidentifiable
  connect failure to `CORE_UNREACHABLE`.
- Item / approval: n/a — the external code/status stays the TS one; only internal classification.

## DEV-012 `CORE_CONFIG_INVALID` for an unparseable core base URL
- Date / task: 2026-11-28 / P2-T01
- TS source: `resolveCoreUrl`
- What Rust does: an unparseable base URL is a boot/config error (`500 CORE_CONFIG_INVALID`);
  TS would produce `502 CORE_CONNECTION_ERROR` per request. Core URLs are validated at startup in
  Rust, so this can only happen after a bad runtime mutation.
- Item / approval: n/a — recorded so the parity harness normaliser covers it if a test injects it.

## DEV-013 Token-cache margin and deterministic jitter
- Date / task: 2026-11-28 / P5-T02
- TS source: `ApiConsumer.ts` token cache
- What Rust does: `EgressConfig` (the production path) sets `token_margin_ms` to
  `TokenCache::TS_MARGIN_MS` (30 s), matching `ApiConsumer.ts`; `TokenCache::DEFAULT_MARGIN_MS` is
  the same 30 s value. Jitter is deterministic FNV-1a over the cache key instead of `Math.random`,
  so a restart does not move the refresh point.
- Item / approval: n/a — the wire cadence matches TS; only the jitter implementation differs.

## DEV-014 `pg-edge` cookie decision returns the caller Authorization verbatim
- Date / task: 2026-11-28 / P2-T02
- TS source: `{admin,merchant}-back/lib/security/sessionCookie.ts`
- What TS does: when an Authorization header is present it calls `next()` and cookie mode is not
  applied; the header is used verbatim by the auth layer.
- What Rust does: `CookieDecision::Bearer(value)` carries that verbatim value (it may not start
  with "Bearer "), so callers must treat it as "forward the caller header unchanged".
- Item / approval: n/a — same behaviour, explicit naming.

## DEV-015 API-token and MFA randomness comes from UUID v4
- Date / task: 2026-11-28 / P3-T08
- TS source: `core-back/lib/auth/{index,mfaChallenges}.ts`
- What Rust does: `pg-domain-auth` derives 32 token bytes and the 4 MFA bytes from `uuid::Uuid::new_v4()`
  (two UUIDs / one UUID slice) because `rand` is not a dependency of that crate. Prefixes, base64url
  shape, length, modulo and hashes are unchanged.
- Item / approval: n/a — the OS CSPRNG is still the source; revisit if a golden vector pins the decoder.

## DEV-016 Session `exp` is enforced against the caller's clock
- Date / task: 2026-11-28 / P3-T08
- What Rust does: `verify_session` sets `validate_exp=false` and checks `exp` against the supplied
  `now`, so verification, revocation and tests use one clock. `exp`/`iss`/`aud` presence is still
  required and the audience/channel check is unchanged.
- Item / approval: n/a — one clock avoids flakiness; the wire contract is unchanged.

## DEV-017 Flow transition error codes match TS again
- Date / task: 2026-11-28 / P5-T05; rewritten 2026-11-29
- TS source: `core-back/engine/flow/DynamicRailEngine.ts` `transition()`
- What Rust does: `effective_status_transition` now returns `INVALID_ATTEMPT_TRANSITION` for a
  non-terminal missing edge and `ATTEMPT_TERMINAL` only for a terminal current status, exactly the
  TS split. It still accepts the two governance edges (`CREATED -> SUCCEEDED|FAILED`) that the
  engine finalizer uses, and no mounted route calls it for a direct transition.
- Item / approval: n/a — the error-code mapping was corrected during the P5/P7 pass.

## DEV-018 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` is pre-checked in Rust
- Date / task: 2026-11-28 / P5-T05
- TS source: `attempt_groups_single_success` DB CHECK / `slotStore.ts`
- What Rust does: `SlotDecision::commit_group` pre-checks the group and returns
  `409 ATTEMPT_GROUP_ALREADY_SUCCEEDED` before the write; TS lets the DB constraint fail.
- Item / approval: n/a — same observable status, better error code; keep the DB constraint.

## DEV-019 Visible-rails ordering: pure crate is weight-only, the route is complete
- Date / task: 2026-11-28 / P5-T05; rewritten 2026-11-29
- TS source: `core-back/engine/flow/VisibleRailsResolver.ts`
- What Rust does: `pg-domain-flow::visible_rails` keeps an exact status/health/canary filter but
  orders by weight and route id only. The mounted checkout resolver
  (`bins/core-rs/src/routes/checkout/visible_rails.rs`) implements all three strategies:
  `EFFECTIVE_COST` (tiered/hybrid cost model), `STRICT_PRIORITY` and `WEIGHTED`, with the TS
  tie-breakers. `min_healthy` remains a Rust-only opt-in knob; `None` is exact TS parity.
- Item / approval: n/a — the observable route behaviour is complete; the pure crate remains for
  callers that only need the filter.

## DEV-020 `jsonwebtoken` uses the RustCrypto provider in pg-domain-auth
- Date / task: 2026-11-28 / P3-T08
- What Rust does: `jsonwebtoken` 12 needs an explicit crypto provider; `pg-domain-auth` enables
  `rust_crypto` on its own dependency (the workspace entry keeps default features). Any other crate
  that issues JWTs must enable it too.
- Item / approval: n/a — same DEV-001 build constraint.

## DEV-021 Report search has 21 providers, not 20
- Date / task: 2026-11-28 / P4-T06
- TS source: `core-back/lib/globalSearch.ts`
- What the design says: 20 providers.
- What Rust does: ports all 21 registered providers (the design text is stale; TS wins).
- Item / approval: n/a.

## DEV-022 Compliance periods use full IANA time zones
- Date / task: 2026-11-28 / P8-T03; rewritten 2026-11-30
- TS source: `Africa/Tripoli` through Intl/chrono-tz.
- What Rust does: `pg-compliance::periods` and `pg-workers::cron` evaluate wall-clock boundaries
  through `chrono-tz` and the full IANA database (any zone, DST, historical transitions). The
  `libya_offset()` helper and `TRIPOLI_UTC_OFFSET_MINUTES` remain only as compatibility constants.
- Item / approval: n/a — current and historical periods match TS.

## DEV-023 XSD subset validator is whitelist-based
- Date / task: 2026-11-28 / P8-T03
- TS source: `core-back/engine/compliance/reporting/xsdCompiler.ts`
- What Rust does: allows element/sequence/choice/attribute/simpleType and rejects
  DTD/ENTITY/include/import; `xs:pattern` is translated into an anchored `regex` program (the
  supported subset is documented in `crates/pg-compliance/src/xml.rs`) and a pattern outside it
  fails closed with a validation issue. Inside `xs:choice` every child's own `minOccurs`/
  `maxOccurs` is enforced, and the exactly-one-emitted rule is unchanged. No arbitrary XSD
  execution is possible.
- Item / approval: n/a — a stricter, smaller language; FIU XSD confirmation remains the gate.

## DEV-024 `spec_hash` uses sha2 and the JS serialisation helpers
- Date / task: 2026-11-28 / P8-T01; rewritten 2026-11-30
- TS source: `core-back/lib/reportEngineSdk/specHash.ts`
- What Rust does: `pg-report-engine::spec_hash` canonicalises objects with the JS array-index /
  UTF-16 key order, formats numbers with `pg_types::js_number_to_string` and hashes with
  `sha2::Sha256`. A committed golden parity test pins the TypeScript bytes for all stored specs.
- Item / approval: n/a — byte-identical for every realistic and extreme number.

## DEV-025 Verified deploy port table differs from the task prompt
- Date / task: 2026-11-28 / D0-T03
- TS source: `deploy/lib/configSchema.ts`, `deploy/deploy.env.example`, `hostPlanner.ts`
- What Rust does: uses the real ports: core 4000 (sandbox 4005), admin 4101, merchant 4102,
  checkout 4103, fake rails 4104/8444, object storage 4095, backup 4090, PostgreSQL 5432,
  PgBouncer 6432, Redis 6379, backup scratch 55432/55433. The prompt's 4010/4015/4020/4021/4022
  do not exist in the TS planner (4010/4015 is the D2 Rust-coexistence listener).
- Item / approval: n/a — TS wins.

## DEV-026 `pgctl config import` maps every example key
- Date / task: 2026-11-28 / D0-T02; rewritten 2026-11-30
- TS source: `deploy/deploy.env.example`
- What Rust does: the importer maps every key of the 268-key `deploy/deploy.env.example` into a
  typed field; `UNTYPED_ALLOW_LIST` is empty and the example produces no `[extra]` entries. Unknown
  future keys still land in `[extra]` with an `UNMAPPED` warning, so nothing is dropped silently.
  Secrets are extracted as `secret:<name>` references and never returned; `secrets.age` is written
  by `pgctl secrets encrypt` (DEV-094).
- Item / approval: n/a — lossless: nothing is dropped silently.

## DEV-027 pgctl config models each edge separately
- Date / task: 2026-11-28 / D0-T01
- What Rust does: `services.edges.{admin,merchant,checkout}` each carry their own ports instead of
  a flat `edges.port`, because the TS planner configures three independent edge services.
- Item / approval: n/a — schema shape; the importer accepts the flat env keys.

## DEV-028 External-database role keys are reported as ignored
- Date / task: 2026-11-28 / D0-T02
- What Rust does: `PG_DB_NAME`/`PG_DB_USER`/`PG_APP_USER`/`PG_REPLICATION_USER` on an external DB
  are consumed but reported as `IGNORED_ENV_KEY`; `DB_*` wins. TS silently ignores them.
- Item / approval: n/a — visible warning, same effective configuration.

## DEV-029 Parity route status is generated, not hand-maintained
- Date / task: 2026-11-28 / P0-T10; rewritten 2026-11-29
- What Rust does: `tools/parity/parity-md.ts` maps every route in the TS inventory to
  `live-rs|ported|scaffold|deferred|todo` from `tools/parity/status.json` and fails if a status is
  missing or the markdown is stale. The current ledger is 1,154 ported, 0 deferred, 0 scaffold and
  0 todo; no route is `live-rs` because nothing is deployed yet. The hand-written `PARITY.md`
  remains the narrative.
- Item / approval: n/a — tooling.

## DEV-030 Release archives use system tar/zstd
- Date / task: 2026-11-28 / D1-T01
- What Rust does: `pgctl release build` invokes `tar --sort=name --mtime=@epoch --owner=0 --group=0
  --numeric-owner` and `zstd -19` instead of in-process crates, because no tar/zstd crate is a
  workspace dependency. A missing tool is a precondition error (exit 3); the resulting archive is
  byte-deterministic for a fixed epoch.
- Item / approval: n/a — build tooling; revisit when the crate table adds tar/zstd.

## DEV-031 SSH runner is unit-tested through a scripted transport
- Date / task: 2026-11-28 / D1-T03
- What Rust does: the `Transport` trait has a `LocalTransport` and a real `RusshTransport`
  (public-key auth, hard timeout, exit status); tests use a scripted transport. No sshd fixture or
  real host was used. Host keys are pinned by SHA-256 fingerprint.
- Item / approval: n/a — the live host test remains a lab action.

## DEV-032 Service install writes the credentials D4 provisions
- Date / task: 2026-11-28 / D1-T02; rewritten 2026-11-29
- What Rust does: systemd units carry `LoadCredential=` paths and the install plan creates
  `/etc/pg/credentials/<service>`. `pgctl service install` resolves every credential from the PKI
  directory and the 0600 secret store and uploads it before installing the unit, so systemd never
  sees a missing source; `--execute` fails closed when a credential cannot be resolved.
- Item / approval: n/a — the D1/D4 ordering is closed; `age` is still the only missing store layer.

## DEV-033 TS/Rust coexistence applies to the core only
- Date / task: 2026-11-28 / D2-T01
- What Rust does: `impl = "both"` plans TS core 4000/4005 and Rust core 4010/4015 with both pools in
  the edge plan. Edges keep one listener per port; coexistence is expressed through the route
  table/pools, not duplicate edge processes.
- Item / approval: n/a — chapter 7 only defines core coexistence ports.

## DEV-034 Zero-downtime socket handoff is implemented
- Date / task: 2026-11-28 / D3-T02/T03; rewritten 2026-11-30
- What Rust does: `pg-http::net` provides an `SO_REUSEPORT` listener, a loopback-only readiness
  endpoint (`GET /health`/`/ready` with the release id) and `PGCTL_LISTEN_REUSE_PORT`/
  `PGCTL_READINESS_PORT` parsing. Core, the three edges, Fake Rails, the object daemon and the
  backup daemon start through it; `pgctl` renders `@next` units and the handoff executor
  (`release/handoff.rs`), rollback/watch and release history exist. A live handoff rehearsal
  remains a lab action.
- Item / approval: n/a — single-node restart fallback is still available (`handoff = false`).

## DEV-035 Generated enum `sqlx(type_name)` values are quoted
- Date / task: 2026-11-28 / P3/P6
- TS source: `core-back/prisma/schema.prisma` enum names.
- What Rust does: the codegen emits `#[sqlx(type_name = "\"MerchantStatus\"")]` (quoted identifier).
  sqlx 0.9 resolves custom types through `to_regtype` and lower-cases unquoted names, so the
  previous `"MerchantStatus"` failed bindings for every CamelCase enum.
- Item / approval: n/a — required for sqlx to find the PostgreSQL type; generated files regenerated.

## DEV-036 Workers use an adaptive next-delay hook
- Date / task: 2026-11-28 / P6
- What Rust does: `Worker::next_delay` (additive) lets the outbox relay shorten its next tick after a
  non-empty drain; default remains the configured interval.
- Item / approval: n/a.

## DEV-037 `attempt.transitioned` read-model projector is implemented
- Date / task: 2026-11-28 / P6; rewritten 2026-11-29
- What Rust does: `OutboxRelayWorker` folds `attempt.transitioned` into one delta per read-model key
  and `apply_attempt_read_model_deltas` writes the `rm_*` projection in the same transaction;
  `rebuild_attempt_read_models` rebuilds it. Expiry/poll write the event with the
  `attemptRepository` payload.
- Item / approval: n/a — the earlier acknowledging-consumer stub is gone.

## DEV-038 Automatic shard repair uses a CAS update
- Date / task: 2026-11-28 / P6
- What Rust does: auto-repair applies `UPDATE … WHERE balance = … AND line_seq = …` instead of the
  TS `FOR UPDATE` + tail read; the pure planner is shared with `pg-domain-ledger`. Only persistent
  PARITY, intact sequence and a correction under the cap are eligible.
- Item / approval: n/a — same invariant, shorter lock hold; verify in the P6 parity run.

## DEV-039 Platform-monitor probes are injected traits
- Date / task: 2026-11-28 / P6
- What Rust does: certificate, Redis, backup, communication and object-storage probes are traits;
  `cert_expiry` needs a reader to be wired by the runtime. Communication readiness opens a case but
  does not fan out `COMMUNICATION_ALERT` notices yet (P6-T04).
- Item / approval: n/a.
- UPDATE (2026-11-30): `worker_ports::monitoring` registers the certificate (PEM reader), backup,
  communication (including the `COMMUNICATION_ALERT` staff notices), object-storage and KYB-backlog
  checks; Redis is wired. The credential verifier and the credential-aware route probe are also
  wired. The only remaining notice difference is the address-only `PLATFORM_ALERT_SMS`/
  `PLATFORM_ALERT_EMAIL` fallback (see DEV-100).

## DEV-040 Core `admin/auth/me` is authenticated in both stacks
- Date / task: 2026-11-28 / P3-T08; rewritten 2026-11-29
- TS source: `core-back/index.ts:163-165` now mounts `requireAuthentication` on
  `/internal/admin/auth/me`; the handler in `core-back/api/internal/admin.ts` is unchanged.
- What Rust does: the mounted policy is a staff session (`Authn::Session`,
  `PrincipalGuard::Staff`) and the dispatcher refuses a missing principal with `401 AUTH_REQUIRED`.
  The body matches the TS fields and adds a `principal` object (the caller's own capability set)
  for the double check; the portal ignores the extra field.
- Item / approval: n/a — the earlier "P7 restores the TS pre-auth response" plan is cancelled
  because the TS route is authenticated now.

## DEV-041 `MTLS_REQUIRED` is a Rust-only development knob
- Date / task: 2026-11-28 / P3-T07
- What Rust does: when false, the CN guard is skipped for local tests; production/default is true.
  TS has no equivalent (Express sits behind the TLS server).
- Item / approval: n/a — test/development only; deploy never sets it.

## DEV-042 mimalloc is the selected allocator
- Date / task: 2026-11-28 / P0-T09
- Measurement: system vs mimalloc, JSON parse +15%, value round-trip +31%, serialize +21%, mixed
  +22%, peak RSS −17% (20k retained events). jemalloc could not build because `make` is absent.
- What Rust does: decision recorded in `BENCHMARKS.md`; every binary enables the `mimalloc`
  feature by default (`default = ["mimalloc"]` in each `bins/*/Cargo.toml`).
- Item / approval: owner decision; re-open if a target host lacks mimalloc support.
- UPDATE (2026-11-29): the global allocator is now compiled in for all nine binaries, not a later
  pass.

## DEV-043 BL-1 needs a twin cluster at 128 posters
- Date / task: 2026-11-28 / P0-T08
- The provided test cluster has `max_connections=100`, so 128 posters (141 connections) cannot run.
  A schema-only twin with `max_connections=300` was created, measured and dropped. A schema-only DB
  also needs the platform-wide `PROVIDER_FEE_EXPENSE` account seeded first.
- Item / approval: n/a — benchmark setup prerequisite, documented in `BENCHMARKS.md`.

## DEV-044 One posting exceeded Prisma's 5 s transaction budget at 128 posters
- Date / task: 2026-11-28 / P0-T08
- Observed 2 errors in ~133,500 postings (`P2028` at 5.3/5.6 s); no commit, D1-D5 still pass.
  Recorded as a baseline defect (GAP-065 context), not silently retried.
- Item / approval: n/a — baseline evidence.

## DEV-045 Fake Rails defaults to port 4104
- Date / task: 2026-11-28 / P9-T01
- TS source: `fake-rails-back/lib/env/index.ts:31`
- The first Rust pass defaulted to 4100 from the task prompt; corrected to the TS default 4104. Deploys
  set `PORT` explicitly, but local runs now match TS.

## DEV-046 Fake Rails transport, TLS and business-time behavior
- Date / task: 2026-11-28 / P9-T01; rewritten 2026-11-30
- What Rust does: webhook delivery supports HTTP and HTTPS (the HTTPS path uses pinned `curl`
  with `--proto =https`); `RSA_SHA256` signing uses the `openssl` CLI; `SOCKET_RESET_MID_STREAM`
  terminates the connection through `req.io().terminate()` (a real TCP abort, verified over a real
  socket, not a 499 response); `FAKE_RAILS_TIMEZONE` accepts any valid IANA zone through
  `chrono-tz` (DST and aliases included; invalid zones are refused at boot); the login limiter uses
  the trusted-proxy-resolved client IP (`FAKE_RAILS_TRUST_PROXY`/`TRUSTED_PROXY_CIDRS`). Optional
  listener TLS/mTLS (`FAKE_RAILS_TLS_CERT_PATH`/`_KEY_PATH`/`_CA_PATH`) and an additive HMAC mode
  for `/control/*` and `/internal/*` are Rust-only hardening; bearer-token callers are unchanged.
  Authorization/cookie/API-key headers are redacted from stored and returned step events.
- Item / approval: n/a — documented in `bins/fake-rails-rs/README.md`.

## DEV-047 Fake Rails statement XLSX writes numeric amount and fee cells
- Date / task: 2026-11-28 / P9-T01; rewritten 2026-11-29
- What Rust does: the dependency-free writer emits real numeric cells for amount and fee (the TS
  `Number(...)` columns) and inline strings elsewhere, so a spreadsheet can sum them; CSV/JSON are
  exact. The sheet is still a single flat store-only ZIP rather than the shared office pipeline.
- Item / approval: n/a — presentation only.

## DEV-048 Backup daemon compresses through the zstd CLI
- Date / task: 2026-11-28 / P9-T02
- What Rust does: `zstd` is in the plan's crate table but was not in the workspace dependency
  list at implementation time; the daemon invokes the system `zstd` CLI (level 6, `-T0`) exactly
  as the TS daemon does. The PGBKv2 wire format is unchanged. Add the crate and switch in-process
  when the root manifest next changes.
- Item / approval: n/a — build/tooling.

## DEV-049 Backup S3/MinIO, SSH/rclone and wal-g/barman tiers are implemented
- Date / task: 2026-11-28 / P9-T02; rewritten 2026-11-30
- What Rust does: `s3_store.rs` performs path-style S3/MinIO requests with an in-process SigV4
  signer and the `curl` CLI for transport (the secret never appears on the command line).
  `ssh_vault.rs` implements the `user@host:/path` rsync tier and `rclone:` remotes with remote
  SHA-256 verification. Local filesystem tiers remain complete. `create_backup_engine` now builds
  `pg-native`, `wal-g` and `barman`; the two alternate engines drive the configured binaries through
  `tokio::process` with the TS argument sets. `build_repository` uses the real S3/SSH stores when
  configured and fails closed with "no backup storage tier is configured" when none is.
- Item / approval: n/a — all three engines and both remote tiers are covered by tests; a live
  WAL-G/Barman host run remains a lab action.

## DEV-050 Backup daemon runs a continuous `pg_receivewal` supervisor
- Date / task: 2026-11-28 / P9-T02; rewritten 2026-11-29
- What Rust does: `wal_streamer.rs` supervises one `pg_receivewal --synchronous` process per cluster
  into a private 0700 spool with capped backoff, and the archive push plus `wal-fetch` ingest and
  restore of streamed partial segments are ported. `object_storage.rs` copies the HOT/COLD blobs,
  seals the KEK escrow and decrypts a bounded drill sample against `pgos1`; the ACTIVE manifest parity
  is unchanged. The live PostgreSQL 18 PITR lab (`tests/live_pg18_pitr_full_test.rs`) exercises base
  backup + archived WAL + two restores.
- Item / approval: n/a — the earlier P9-T02 gap is closed.

## DEV-051 Checkout SSE/body and response-header deviations
- Date / task: 2026-11-28 / P2-T03
- What Rust does: one reqwest pool (64 idle/host) rather than separate 64-request and 128-SSE
  agents (per-IP stream cap and 10-minute deadline retained); sandbox calls add
  `x-execution-plane`/`x-sandbox-proxy`; sandbox `railCode` is a real query parameter (TS appends it
  into the path); checkout responses do not relay `x-pg-served-by`/`x-pg-min-lsn` (TS does not);
  `cross-origin-resource-policy: cross-origin` follows checkout TS, not the chapter 2 prose;
  ETags are not emitted; responses keep `cache-control: no-store` unless a handler overrides;
  malformed percent escapes map to `400 BAD_REQUEST`; the request log uses tracing fields.
- Item / approval: n/a — TS parity; brotli now supported.

## DEV-052 Edge request-id echo and access logs
- Date / task: 2026-11-28 / P2-T03..05; rewritten 2026-11-30
- TS source: `*/lib/requestLogger/index.ts` resolves and forwards the id but never sets a response
  header (chapter 2 §2 says edges echo it).
- What Rust does: all three edges resolve one request id, forward it to core, echo it on the
  response and write the structured access log (`access_log.rs`/`logging.rs`) with method, route
  pattern, status, duration, db fields (zero on the edge), actor and 5xx/4xx level. The core still
  echoes `x-request-id`. Echoing is the chapter 2 contract, not the TS implementation.
- Item / approval: n/a — deliberate additive header; turn off with the two `apply_request_id`
  calls if strict TS byte parity is preferred.

## DEV-053 Edge byte relay, query parsing and HEAD/OPTIONS
- Date / task: 2026-11-28 / P2-T05; rewritten 2026-11-30
- What Rust does: response bodies are relayed byte-for-byte instead of JSON re-serialisation;
  multipart is hand-parsed after the LAN/auth limiters; query parsing is flat (Express 5's default
  `simple` parser, so bracket syntax is not expanded); one shared reqwest pool; HEAD preserves the
  GET `content-length` without bytes (Express behaviour) and the default OPTIONS responder matches
  Express's sorted `Allow` list. A CORS-enabled OPTIONS answers `204` with `Vary: Origin`, like the
  `cors` package. `x-request-id` is forwarded and echoed (DEV-052). The IPv6 `/56` limiter grouping
  and `RateLimit-*`/`Retry-After` headers match `express-rate-limit`.
- Item / approval: n/a — all routes are served; the remaining differences are the OPTIONS ordering
  before auth/limiters, successful-response `RateLimit-*` headers and streaming-log duration.

## DEV-074 Gateway egress error codes are an `API_*` family
- Date / task: 2026-11-28 / P5-T02
- TS source: `core-back/engine/apiConsumer/ApiConsumer.ts:134-159`
- `ApiConsumerError` carries `status`, `rawText`, `data`, `retryable` and `moneyUncertain` but no
  `code`. Rust therefore keeps the `compileUrl`/SSRF codes for a refused destination
  (`PRIVATE_HOST`, `HOST_NOT_ALLOWED`, `INSECURE_URL`, `DNS_FAILURE`, `HEADER_INJECTION_BLOCKED`, …)
  and adds a stable `API_*` family for what TS has no code for (`API_TIMEOUT`,
  `API_NETWORK_ERROR`, `API_RESPONSE_TOO_LARGE`, `API_REDIRECT_FORBIDDEN`,
  `API_JSON_DEPTH_EXCEEDED`, `API_XML_DTD_FORBIDDEN`, `API_INVALID_JSON`, `API_HTTP_ERROR`,
  `API_REQUEST_INVALID`) plus the credential/config codes (`API_KEY_CREDENTIAL_MISSING`,
  `API_TOKEN_ENDPOINT_REQUIRED`, `API_MUTUAL_TLS_MATERIAL_MISSING`, …). A caller that needs the TS
  `STEP_REQUEST_INVALID` refusal maps the auth/config codes itself.
- Item / approval: n/a — additive identifiers, no behaviour change.

## DEV-054 `API_KEY` with `apply: BODY` edits a structured body
- Date / task: 2026-11-28 / P5-T02
- TS source: `ApiConsumer.ts:611-668`
- TS serialises the body first and then requires an object for body placement, so every body shape
  either throws (`API_KEY body authentication requires an object body`) or silently ignores the
  assignment (`URLSearchParams` gets a JS property, not a form field). Rust injects the field into
  the structured JSON object or form body **before** serialization and refuses a multipart, XML,
  text or binary body with `API_BODY_PLACEMENT_UNSUPPORTED`. A gateway configured for body placement
  therefore now receives the key; the signature (when used) also covers it.
- Item / approval: n/a — the TS behaviour is a defect; recorded as a behaviour change.

## DEV-055 Mutual TLS trusts a per-credential CA by augmentation
- Date / task: 2026-11-28 / P5-T02
- TS source: `ApiConsumer.ts:543-556`, `:950-966`
- Bun's `fetch(..., { tls: { cert, key, ca } })` replaces the trust store with `ca`. Rust builds the
  client with reqwest (`Identity::from_pem`, `add_root_certificate`), which *adds* the credential CA
  to the platform roots; the client certificate and key come from the `certificate`/`privateKey`
  credentials, or from `pg_mtls::ClientTlsPaths` files in a deployment. TLS 1.2 and 1.3 are allowed
  (third-party gateways still speak 1.2; `pg_mtls::client_config` pins 1.3 for internal mTLS). One
  client is cached per `(host, pinned address, SHA-256 of the material)` in a bounded LRU.
- Item / approval: n/a — documented trust-store semantics.

## DEV-056 Rotating refresh tokens are kept in memory and a forced refresh keeps them
- Date / task: 2026-11-28 / P5-T02
- TS source: `ApiConsumer.ts:729-762`, `:811-818`
- TS persists a `new_refresh_token` through `rotatingRefreshTokenPersistence` and otherwise keeps
  using the stored credential until the process restarts. Rust hands every rotation to an optional
  `RefreshTokenSink` and also caches the newest refresh token, so the next grant uses it even
  without a sink. A 401-triggered forced refresh deliberately keeps the cached refresh token (TS
  would reuse the stale credential). `refresh_period_ms` is stored on the cached token so the TS
  `expires_in * 1000 - 30_000` cadence (and an explicit period) is reproduced; jitter is
  deterministic (FNV-1a) instead of `Math.random`.
- Item / approval: n/a — equivalent or safer token rotation.

## DEV-057 Multipart boundaries, XML/text content types and the flat query list
- Date / task: 2026-11-28 / P5-T02
- TS source: `ApiConsumer.ts:611-637`, `compileUrl.ts:179-219`
- Multipart: TS lets `fetch` serialise `FormData`; Rust generates `----pgw<uuidv7>` and writes the
  parts itself (same wire format), rejecting CR/LF/quotes in a field name or filename. XML and text
  bodies set `application/xml` / `text/plain; charset=utf-8`; TS sends a raw string with no default
  content type. A caller-supplied `content-type` always wins in both.
- Query: the executor takes flat `(name, value)` pairs and percent-encodes them like
  `encodeURIComponent` (space → `%20`); the flow selector's `compileUrl` now also supports nested
  `QueryValue`/`arrayFormat` and `{{param}}` path substitution for flow-defined requests.
- Item / approval: n/a — documented subset.
- UPDATE (2026-11-29): path templates and the nested query compiler landed in
  `crates/pg-flow-engine/src/selector.rs`; the flat executor signature remains for adapter callers.
  Multipart boundaries are `----pgw<uuidv7>` instead of the fetch-generated token, and XML/text
  bodies still gain a default content type where TS sends a bare string.

## DEV-058 The token endpoint follows the egress policy, and 5xx answers use the retry policy
- Date / task: 2026-11-28 / P5-T02
- TS source: `ApiConsumer.ts:453-481`, `:764-779`
- TS always requires HTTPS for a token endpoint, even for a development Fake Rails host; Rust
  validates it with the same policy as the call, so `allow_insecure_http` also permits a local token
  endpoint. TS retries an `ApiConsumerError` thrown by `responseError` (any 5xx) under the retry
  policy; Rust reproduces that, including a 5xx on the resend after a 401. A token-endpoint 5xx is
  therefore retried once for a safe call, where TS marks the token error non-retryable.
- Item / approval: n/a — consistent retry semantics; no money path changes.
- UPDATE (2026-11-29): the plaintext token-endpoint relaxation is now narrower than stated: the
  token policy clears `allow_insecure_http` unless `allow_private_hosts` is also set, so only the
  scoped Fake Rails host can use it. `executor.rs` documents the condition.

## DEV-063 Ledger persistence is the raw-SQL path with an always-scoped currency
- Date / task: 2026-11-28 / P5-T04
- TS source: `engine/ledger/LedgerPoster.ts`, `lib/storageEngine/ledgerShardWriter.ts`,
  `engine/ledger/ShardRepair.ts`
- What Rust does: `pg-ledger` implements only the raw-SQL posting path; `LEDGER_RAW_SQL=false` is
  refused (`LEDGER_RAW_SQL_REQUIRES_RAW_PATH`) instead of running the Prisma fallback. The template
  always carries a currency, so account resolution is always currency-scoped (TS filters only when
  the posting context supplies one). Ids are generated in Rust (`Uuid::now_v7()`); repair apply is
  a compare-and-set on `(current_balance, line_seq)` instead of `FOR UPDATE` plus the frozen
  part/tail read; amounts are rounded to 4 dp in Rust before binding; shard widths are read per
  posting (no 3 s process cache); `verify_shard` is read-only and checkpoint advance stays in
  `pg-workers`. Repair writes `gl_shard_repairs` but not the audit row or operator-case note
  (those belong to the audit/case libraries).
- Item / approval: n/a — same money semantics, stricter currency context, shorter repair lock.

## DEV-064 PKI uses ECDSA P-256 and bundles leaves with the intermediate
- Date / task: 2026-11-28 / D4-T01
- TS source: `deploy/lib/pkiManager.ts` (`generate-mtls-certs`, RSA leaves, root-only trust anchor).
- What Rust does: root, intermediate and leaves are ECDSA P-256 (optional RSA leaves are not
  implemented). Leaf `.crt` files contain leaf + intermediate so a root-only trust store verifies
  them; `internal-ca.crt` stays root-only. Production leaves default to 90 days, `pki dev` leaves to
  825 days with the TS `core-back` CN. `pki verify` treats a leaf inside the renewal window as a
  failure, matching `--check-certs`; `pki renew` refuses when the CA itself is inside the window.
  The CRL is signed by the intermediate with a 30-day `nextUpdate` and rotation re-signs it.
- Item / approval: n/a — same chain and CN/SAN table; smaller keys and a portable bundle.

## DEV-065 D5 storage settings live in a `[storage]` overlay
- Date / task: 2026-11-28 / D5-T01..T05
- TS source: `deploy/lib/configSchema.ts` (`PG_RAM_GB`, `PG_IO_METHOD`, `PGBOUNCER_*`,
  `REDIS_*`, `KYB_*`) and chapter 7 §7 (`[postgres]`, `[pgbouncer]`, `[redis]`).
- What Rust does: `pg-deploy-plan::storage` owns the D5 knobs and reads a `[storage.<component>]`
  table; top-level `[postgres]`, `[pgbouncer]`, `[clamav]`, `[audit]` and `[log]` are accepted as
  aliases. They are removed before `PgctlConfig` deserialises (it denies unknown keys). `[redis]`
  stays in `pg-deploy-config`; only the new keys (`engine`, `acl`, `maxmemory`, `ha`, ...) are in
  `[storage.redis]`.
- Item / approval: n/a — temporary boundary. When `pg-deploy-config` models the D5 settings, move
  them into the document model and keep this loader as the compatibility alias.

## DEV-066 Storage TLS uses the internal CA, never a self-signed certificate
- Date / task: 2026-11-28 / D5-T01..T03
- TS source: `postgres18Provisioner.ts` (`pgTlsCommands`) and `pgbouncerTlsCommand` run
  `openssl req -x509`; the deploy gate then uses `sslmode=no-verify`.
- What Rust does: the plan requires `server.crt`, `server.key`, `ca.crt` and `crl.pem` under the
  component TLS directory and converges ownership/mode. The leaves are issued by `pgctl pki`
  (D4-T02). Links default to `verify-full`; `require` and `verify-ca` are explicit coexistence
  settings and produce a warning. `pg_hba.conf` defaults to `clientcert=verify-ca` (not
  `verify-full`) because one PgBouncer certificate cannot match both pooled roles; `verify-full`
  remains an option for direct-only deployments and warns when a pooler is enabled. Replication
  rules stay SCRAM-only: `pg_basebackup` has no client certificate, and the design scopes client
  certificates to application roles.
- Item / approval: D5 plans are target architecture. `pgctl pki` issues the storage leaves and the
  per-role client certificates (`postgres`, `audit`, `log`, `redis` client specs), and the PgBouncer
  client leg uses `{user}.crt`/`{user}.key`.
- UPDATE (2026-11-29): the per-role certificates landed, so the remaining difference is only the
  pooled app role's `verify-ca` (one pooler certificate cannot match every role); direct roles and
  the owner use `verify-full`.

## DEV-067 PgBouncer auth file contains SCRAM verifiers, not plaintext passwords
- Date / task: 2026-11-28 / D5-T02
- TS source: `pgbouncerUserlist` writes `"user" "password"` in clear.
- What Rust does: the userlist contains `"user" "{{scram:<secret>}}"`; the executor derives the
  SCRAM-SHA-256 verifier from the secret store at apply time. `auth_type = scram-sha-256` is
  unchanged.
- Item / approval: n/a — no plaintext credential is written to disk or captured in a log.

## DEV-068 One pgctl-owned Redis configuration path
- Date / task: 2026-11-28 / D5-T03
- TS source: `redisProvisioner.ts` writes `/etc/redis/redis.conf.d/zz-pg-switch.conf`,
  `/etc/redis/redis.conf` and `/etc/valkey/valkey.conf` plus drop-ins for both flavours.
- What Rust does: `/etc/pg-redis/redis.conf` (and `users.acl`) is the single source, and a drop-in
  resets `ExecStart=` to `<redis-server|valkey-server> /etc/pg-redis/redis.conf`. This converges
  identically on Debian and Arch and avoids three drifting copies. Unit detection, restart-only-on
  -change and the firewall allowlist are the TS rules.
- Item / approval: n/a — representation choice; both engines are covered by tests.

## DEV-069 PGDG is the default source and `io_method = auto` resolves to `worker`
- Date / task: 2026-11-28 / D5-T01
- TS source: installs the distro package; no `io_method` setting.
- What Rust does: `storage.postgres.source = "pgdg"` (default) writes the pinned PGDG apt
  repository before installing `postgresql-18` (chapter 7 §9; fixes hosts without a distro
  package). `io_method = auto` renders `worker` in the static plan, probes kernel/liburing support
  and re-renders as `io_uring` at apply time.
- Item / approval: explicit `source = "distro"` keeps the TS behaviour; the probe result is a
  fact, not plan input, so the plan stays deterministic.

## DEV-070 Synchronous standbys are opt-in
- Date / task: 2026-11-28 / D5-T01
- TS source: `synchronous_standby_names` is never set (asynchronous replication).
- What Rust does: `storage.postgres.sync_standbys` defaults to `false`. When enabled it renders
  `ANY 1 (<slots>)` and the replica's `primary_conninfo` sets a matching `application_name`.
- Item / approval: design S-DB-12 says "benchmark first"; rendering it on a fresh primary would
  block every commit until the standby connects. Enable it after the replica is streaming.

## DEV-071 Audit/log DDL lives in dedicated migration histories
- Date / task: 2026-11-28 / D5-T05; rewritten 2026-11-29
- TS source: `auditAndLogDbProvisioner.ts` embeds `AUDIT_DB_BASE`/`LOG_DB_BASE`.
- What Rust does: `db/audit/migrations/20261129130000_audit_database_bootstrap` plus
  `20261129130100_audit_integrity` and the matching `db/log` pair own the DDL;
  `core-rs migrate audit deploy|status` and `migrate log deploy|status` run them through a separate
  `schema_migrations` table (never Prisma's). The plan no longer carries the audit/log DDL as an
  inline SQL step. Both tiers normally share `pgw_owner`, so they must use one owner password
  reference; the planner rejects two different references when both are present.
- Item / approval: n/a — P10-T02 is complete.

## DEV-072 Provisioner execution converges hosts through D5
- Date / task: 2026-11-28 / D5-T01..T05; rewritten 2026-11-29
- What Rust does: `pgctl provision plan` prints the JSON plan; `--execute` and `provision apply`
  converge it through `provision_exec`: host-key-pinned SSH, hash-verified uploads, secrets from the
  age v1 store (or the legacy 0600 plaintext store), fact probes, convergence markers and a
  fail-closed stop on the first error. nftables (`firewall plan|apply|verify`) and
  `local status|smoke` are implemented.
- Item / approval: n/a — the D5 planner/executor split is complete; a live multi-host run is a lab
  action.

## DEV-073 PgBouncer runs from a pgctl-owned unit
- Date / task: 2026-11-28 / D5-T02
- TS source: keeps the packaged unit and adds only a `KillSignal=SIGINT` drop-in.
- What Rust does: writes `/etc/systemd/system/pgbouncer.service` (packaged unit override) with
  `KillSignal=SIGINT`, `TimeoutStopSec=15s`, `Type=notify`, `User=postgres`, `NoNewPrivileges`,
  `ProtectSystem=strict` and `ReadWritePaths`. `ExecStart=/usr/bin/env pgbouncer ...` keeps the
  binary path portable.
- Item / approval: n/a — same stop semantics as the TS drop-in, stronger sandbox.

## DEV-075 Flow engine persists per step and keeps the response that produced output
- Date / task: 2026-11-28 / P5-T03
- TS source: `engine/flow/DynamicRailEngine.ts`, `engine/flow/StepExecutor.ts`
- What Rust does: step/phase results are persisted per step (the TS persists per phase) so
  `advance_step` can resume; `previousResponse` must be encrypted at rest by the DB adapter. The
  phase response keeps the last response that actually produced one, where TS overwrites it with
  `undefined` (which would make the seeded HTTP-then-ASSERT card flow untrusted). HTTP 3xx maps to a
  failed step result `GATEWAY_REDIRECT_BLOCKED` instead of a thrown phase error, and every HTTP
  status is returned to the status rules. `matches` uses the in-crate JS-subset matcher (no
  lookaround/backrefs; no regex crate is pinned). `to_number` is allowed only for non-money;
  `to_int` keeps the negative sign (TS drops it). `LOCAL_SETTLEMENT_RECONCILE` uses the loaded
  attempt snapshot. The multipart boundary is owned by the egress adapter, and `initiate` returns
  `SUCCEEDED` while persisting `AWAITING_CUSTOMER` as TS does.
- Item / approval: n/a — same observable lifecycle, more durable resume data.

## DEV-076 P4 read routes reject malformed ids with 404/400 instead of Prisma 500
- Date / task: 2026-11-28 / P4-T02..T08
- TS source: the Express handlers pass path params straight to Prisma; a non-UUID id raises
  P2023 and the generic error handler returns `500 SERVER_ERROR`.
- What Rust does: `require_uuid_param`/`validate` parse the id first and return the route's typed
  `404` (or `400 INVALID_BODY` where the module documents it), so a malformed id is not a server
  error. Deterministic tie-breakers are added where Prisma leaves order unspecified; read routes
  use `pools.main` until the P3 replica router is wired; object-storage health/asset reads fall back
  to the documented TS `UnavailableBlobStore` shape when no daemon client is configured. Exports
  append the same `audit_log`/`audit_outbox` rows as TS. Report-engine transcript and a few
  authoring artefacts are deferred with explicit 501s.
- Item / approval: n/a — same successful responses, no 500 for caller input.
- UPDATE (2026-11-30): the report-engine transcript and authoring routes, including the derived
  report-context samples (DEV-089/DEV-101), are ported. Replica-safe reads use
  `routes::common::read_pool` (`ReplicaRouter`, 2,000 ms lag or `x-pg-min-lsn`); reads that must
  observe the caller's write still use `pools.main`, and the TypeScript routes also read the primary
  Prisma client, so this is not an observable difference.

## DEV-077 Flow adapters use worker_cursors and keep egress statuses as responses
- Date / task: 2026-11-28 / P5-T05
- TS source: `engine/runtime/attemptRepository.ts`, `slotStore.ts`, `ApiConsumer.ts`.
- What Rust does: the per-step cursor is stored in `worker_cursors` under
  `flow-cursor:{attemptId}:{phase}` (no new table). Merchant-direct zero commission returns
  `409 MERCHANT_DIRECT_ZERO_COMMISSION` instead of claiming a journal (TS returns `null`);
  `SUSPENSE_SETTLEMENT` always debits `GATEWAY_CLEARING` because `ScenarioPosting` has no
  ownership mode. Slot failures are wrapped by the engine as `409 SLOT_RESERVATION_FAILED` with the
  TS `PAYMENT_LINK_SLOT_UNAVAILABLE` message (the TS store has no `LINK_BUSY` code). Non-2xx
  egress answers are returned as `EgressResponse` for the status rules; transport errors keep the
  `retryable`/`money_uncertain` flags. Writes have `*_on(&mut PgConnection)` forms so slot commit,
  ledger posting and status write join one transaction.
- Item / approval: n/a — same lifecycle; adapter-level transaction ownership documented.

## DEV-078 Remaining workers use full IANA zones and an injected notice cipher
- Date / task: 2026-11-28 / P6-T07; rewritten 2026-11-30
- TS source: `engine/workers/{JournalPartitionWorker,JoinRequestExpiryWorker,ExpiryHousekeepingWorker,StatementScheduleWorker,ConsistencyAuditWorker,RetentionWorker}.ts`, `lib/cron.ts`.
- What Rust does: the 5-field cron parses any valid IANA zone through `chrono-tz` (invalid names
  are refused at boot, never silently mis-evaluated). EMAIL/SMS notices are queued through an
  injected `NoticeAddressCipher`; without a cipher the in-app notice still queues and external rows
  are skipped with a warning rather than queued undeliverable. Retention also deletes
  `dispute_attachments` before disputes (the table post-dates the TS worker with
  `ON DELETE RESTRICT`); dependent deletes are bounded by the attempt batch; ledger tables are
  never purged. The workers take an explicit config struct and do not read env vars (the binary
  config layer owns `WORKER_*`, `RETENTION_DRY_RUN`, `CONSISTENCY_AUDIT_REPAIR`).
- Item / approval: n/a — same schedules and data effects; explicit configuration boundary.

## DEV-079 Checkout builds one RailEngine per attempt
- Date / task: 2026-11-28 / P5-T06
- TS source: `core-back/engine/runtime/platform.ts` (one engine per process with per-attempt bound egress)
- What Rust does: `bins/core-rs/src/routes/checkout/service.rs` owns the shared ports (store, slots,
  provider, egress factory, ledger, vault, transition sink, case sink). `engine(&attempt)` binds the
  egress/credential ports to the attempt's pinned gateway version and credential set and constructs a
  `RailEngine` for that request. The factories and caches (token cache, mTLS clients, flow-step cache)
  are shared, so only the small engine struct is per attempt.
- Item / approval: n/a — same transaction/behaviour; a measured per-request construction cost is
  recorded in BENCHMARKS once the money path is live.

## DEV-080 The attempt guard owns its SQL transaction
- Date / task: 2026-11-28 / P5-T05
- TS source: `core-back/engine/guards/AttemptGuardPipeline.ts`
- What Rust does: `pg-guard` contains the pure rules (form/screening/AML/velocity) and the single
  `run_guard` transaction (link lock, slot reserve, attempt/group/AML case creation, audit). The
  checkout route only loads the pinned configuration and calls it.
- Item / approval: n/a — same boundaries; the split keeps the SQL comparable to the TS method.

## DEV-081 Executable governance is split by subject family
- Date / task: 2026-11-28 / P7-T01; rewritten 2026-11-29
- TS source: `core-back/engine/governance/GovernanceExecution.ts` (one 4,630-line module, 22 subjects)
- What Rust does: `pg-gov-exec` keeps the dispatcher/checker table in `common.rs` and splits the
  handlers into `commerce.rs`, `finance.rs`, `compliance.rs`, `storage.rs` and `gateway.rs`. The
  commerce family covers merchant/wallet/application/POS/user/join/owner/commission/velocity; finance
  covers adjustment/AML case/operator case/shard repair/route health; compliance covers reporting
  rules, regulatory reports, schemas and filing adapters; storage covers legal holds; gateway covers
  version activation. `BACKUP_POLICY` and `PLATFORM_SETTING` stay with their routes as in TS. A
  subject with no handler answers `409 NO_EXECUTABLE_SUBJECT`, the TS code.
- Item / approval: n/a — same dispatcher rules and error envelope.

## DEV-082 `lettre` and `bcrypt` are workspace dependencies
- Date / task: 2026-11-28 / P6-T04, P7-T02/T09
- TS source: `nodemailer` SMTP transport and `bcrypt` password hashing.
- What Rust does: `lettre` 0.11 (`tokio1-rustls-tls`) sends email; `bcrypt` 0.19.3 (cost 12) hashes
  passwords in the auth routes and the bootstrap CLIs. Both are already in the plan's crate table or
  replace an equivalent Node dependency; no new algorithm is introduced.
- Item / approval: n/a — build environment has no OpenSSL development requirement (rustls).


## DEV-083 Guard error keeps SQLSTATE only for the replay decision
- Date / task: 2026-11-29 / P5-T05
- TS source: `engine/guards/AttemptGuardPipeline.ts`, `api/internal/checkout.ts:1285`
- What Rust does: `GuardError` carries `sqlstate` so the initiate route can recognise `23505` and
  serve the concurrent `(link, idempotency_key)` winner; every other SQLSTATE becomes the generic
  `500 SERVER_ERROR` the TS handler would produce. `run_guard` joins the caller's transaction and
  never commits.
- Item / approval: n/a — same observable replay body.

## DEV-084 Checkout return inquiry must use the shared cooldown
- Date / task: 2026-11-29 / P5-T06
- TS source: `checkout.ts:1793-1806` (`getAuthStateStore().flagRemainingMs` + `setFlag`)
- What Rust does: `routes/checkout/return_cooldown.rs` uses the shared auth-state Redis connection
  with an atomic `SET return-inquiry:<attemptId> 1 NX PX 10000`, so every core instance shares one
  window. The bounded process-local map is used only when `REDIS_URL` is not configured. A
  configured but unreachable Redis fails closed (no inquiry) rather than falling back to the map.
  A denied/no-store decision still answers the stored status; the gateway inquiry is the only
  thing skipped. This is stricter than the TS availability fallback on a Redis error and closes
  the multi-instance `VERIFYING` race.
- Item / approval: n/a — parity plus a hardening correction (the TS read-then-set pair is not
  atomic).

## DEV-085 Report engine execution, chrome and assets are wired
- Date / task: 2026-11-29 / P8-T01/T02; rewritten 2026-11-29
- TS source: `PostgresReadOnlyExecutor.ts`, `ReportExecutor.ts`, `QueryAstToSqlCompiler.ts`,
  `TransformPipelineExecutor.ts`, admin/merchant Studio hosts
- What Rust does: `pg-report-engine` implements the read-only executor (REPEATABLE READ, statement/
  lock/idle timeouts, rollback), compiler (all scalar/aggregate/where/join/scope/window forms),
  transforms (39 ops, precision 40), mock preview, chrome variables and `verificationSha256`; 165
  tests pass including a live PostgreSQL pool. Studio routes verify/save/publish/archive/clone/chrome
  against the same artefacts. `resolve_chrome` and the ZIP asset bundle reader
  (`report_host/assets.rs`, `zip` 9.9) resolve host chrome and merchant/platform assets, and the
  admin transcript is mounted. `SERVER_PDF` answers the TS `501 SERVER_PDF_NOT_CONFIGURED` for that
  request mode; `CLIENT_PAGED_VECTOR` executes.
- Item / approval: n/a — the SQL text differs only by explicit enum casts (`$n::"Enum"`).

## DEV-086 Migrator writes Prisma-compatible rows but inserts after success
- Date / task: 2026-11-29 / P10-T01; rewritten 2026-11-29
- TS source: `core-back/prisma/migrations`, Prisma 7.10 `_prisma_migrations`
- What Rust does: `backend-rs/db/` holds the 51 migrations verbatim (the 51st is
  `20261129160000_retention_role_and_purge`); the migrator writes the exact Prisma row shape (padded
  SHA-256 checksum, UUID v4 id, `applied_steps_count = 1`), refuses dirty or changed checksums, and
  uses the session advisory lock. Transactional success leaves no dirty row because the row is
  recorded after the script commits; Prisma records the in-progress row first. The row/checksum
  shape is covered by the migrator tests and was compared with a live Prisma 7.10 deploy for the
  pre-retention set; the 51st migration is applied by the same path. The audit and log databases
  are separate `schema_migrations` histories (`20261129130000`/`130100`), not Prisma tables.
- Item / approval: n/a — same end state for a successful deploy; a failed script is never left
  masquerading as clean.

## DEV-087 Seeders reuse committed snapshots
- Date / task: 2026-11-29 / P9-T05/T06 (completed 2026-11-29)
- TS source: `prisma/{seed,seedBlueprints,platformSettingsSeed,seedFakeRails}.ts`,
  `prisma/syntheticSeeder/**`
- What Rust does: the base seeder embeds committed JSON snapshots generated by
  `backend-rs/tools/seed-snapshot/gen.ts` (checksum-verified at run time, `--check` in the gate) so
  values cannot drift by transcription. The synthetic seeder is a complete port: generators 01-09
  (including reconciliation/settlement sweeps, refunds/disputes/cash-outs/manual adjustments,
  AML/governance queues and operator cases), the topological writer for all 56 collections, the
  invariant suite, the Vault pass, the Fake Rails sync, the reconciliation statement attachment and
  the KYB object-storage enrichment (preview PDFs, owner documents, revalidations, review dates).
  The pre-write audit fails the run before any row and the post-seed audit is real SQL over every
  generated table.
- Item / approval: n/a — identical data, one generator at a time.

## DEV-090 Synthetic seeder enrichment uses the routed vault client
- Date / task: 2026-11-29 / P9-T06
- TS source: `prisma/syntheticSeeder/sync/{enrichKybDocuments,attachReconciliationStatements}.ts`
- What Rust does: `synthetic_seed::objstore` builds the same client the routes use
  (`OBJECT_STORAGE_DAEMON_URL` mTLS, otherwise `OBJECT_STORAGE_ROOT_DIR`, otherwise the development
  root with the `DATABASE_URL`-derived dev KEK; production refuses the local fallback). It stages
  the STAGING row before the pgos1 blob, binds the `KYB_DOCUMENT`/`RECON_RUN` lock and promotes
  with the namespace retention; an INFECTED synthetic document is quarantined like a live scan.
  Two observable differences: the generator-08 notice channel is the first matching template
  channel (TS picks one at random; every generated row still matches a real template), and the
  DB-gated test intentionally leaves its `storage_objects`/locks behind because
  `storage_object_locks` is append-only and the synthetic objects are tagged
  `metadata.synthetic = true` instead of being deleted.
- Item / approval: n/a — same vault semantics; recorded for the parity harness.

## DEV-088 Gateway suite exercises a real mock-gateway HTTP server
- Date / task: 2026-11-29 / P7-T07; rewritten 2026-11-29
- TS source: `MockGatewayServer`, `GoLiveGateValidator`
- What Rust does: `bins/core-rs/src/mock_gateway.rs` ports the 15 scenarios and also provides
  `MockGatewayServer::start`, an ntex listener on `127.0.0.1:0` serving the six TypeScript
  endpoints, for an external harness. The flow engine can use the in-process `MockEgress` instead,
  which dispatches by phase and returns the same body. The go-live gates, evidence rows and audit
  are real.
- Item / approval: n/a — same report for the same input; no scenario is fabricated.

## DEV-089 Derived report-context samples are implemented
- Date / task: 2026-11-29 / P7/P8; rewritten 2026-11-30
- What Rust does: gateway AI transcript/spec verify/import, credential/route probes, report asset
  ZIPs, XSD authoring/compile/simulate, regulatory XML/XLSX/DOCX output, the mock gateway and the
  derived `PAYMENT_ATTEMPT`/`AML_CASE`/`REGULATORY_REPORT` sample contexts are all mounted;
  `tools/parity/status.json` reports 1,154 ported routes and 0 deferred. The stored `SCHEMA` sample
  and the derived sources answer the same payloads as TS; `SERVER_PDF` answers the same TS 501 for
  that mode.
- Item / approval: n/a — a refused authoring request changes no money, case or audit state.

## DEV-090 KYB document bytes come from the vault row, not a dropped ciphertext column
- Date / task: 2026-11-29 / P6 worker ports
- TS source: `core-back/lib/objectStorageSdk/index.ts:743-812` (`readForScan`, `applyScanVerdict`)
- What TS does: reads `storageObject` by id, decrypts with the in-process object-storage SDK and
  writes the AV verdict into the same row inside one transaction.
- What Rust does: `worker_ports::kyb::ObjectStorageKybContentSource` reads the same row through
  `pg_objstore` (`RemoteMtlsBlobStore` or `FsBlobStore` + `KekKeyring`, `pgos1`) and reproduces the
  guards, promotion and quarantine SQL. A document without `storage_object_id` is searched by its
  shared `storage_key`; the pre-v36 `kyb_documents.content_ciphertext` column was dropped by schema
  36, so no byte source remains and the worker reports "no shared object-storage content".
- Item / approval: n/a — same observable verdict; the legacy path fails closed.

## DEV-091 Baseline and custom report outputs use the Rust writers
- Date / task: 2026-11-29 / P6 worker ports; rewritten 2026-11-30
- TS source: `ReportGenerationService.ts`, `XsdXmlGenerator.ts`, `baselineSchemas.ts`
- What TS does: compiles the stored XSD AST, resolves mapping blueprints (including code maps and
  transforms) and renders any schema; PORTAL/PDF/DOCX renderers are separate modules.
- What Rust does: the four provisional baselines (STR/LTR XML, PSP-M/AML-Q/AML-A XLSX + LTR
  supporting workbook) are rendered by `pg_compliance::baseline` (fixed goAML shape) and
  `pg_office::render_workbook` (`rust_xlsxwriter`). The scheduled worker renders a custom XML
  schema through `render_custom_xml` and the DOCX narrative through
  `pg_office::render_regulatory_docx`; a schema that is missing, not compiled or fails validation
  stores a `NOT_GENERATED` output with an explicit error. XML validation is a safe parse plus the
  schema state.
- Item / approval: n/a — the provisional schemas cannot file (`REPORT_SCHEMA_NOT_CONFIRMED`); a
  confirmed schema is rendered by the same generic generator.

## DEV-092 AuditShipperWorker is a cluster singleton
- Date / task: 2026-11-29 / P6 AuditShipper
- TS source: `core-back/lib/storageEngine/outboxWorkers.ts:972-1166`
- What TS does: every core node starts the shipper; a `lease_until` claim makes the batches safe.
- What Rust does: the same lease claim, append and mark, registered as a singleton (`worker:
  AuditShipperWorker` advisory lock) to keep the append order obvious. The lease still makes a
  manual second shipper safe, and the row id is the append idempotency key.
- Item / approval: n/a — observable effect is identical; the singleton is an operational choice.

## DEV-093 `rust_xlsxwriter` 0.104 is a workspace dependency
- Date / task: 2026-11-29 / P8-T03
- TS source: `core-back/lib/xlsx/regulatoryWorkbook.ts` (`xlsx`/ExcelJS output)
- What the plan said: XLSX rendering was a later step; no crate was pinned.
- What Rust does: `pg-office::render_workbook` uses `rust_xlsxwriter` 0.104 (already present in the
  build image cache). A numeric cell keeps its exact decimal string through the pipeline and is
  converted to the Excel number only at the cell boundary, exactly like the TypeScript workbook
  (Excel stores an IEEE double); money arithmetic never sees an `f64`.
- Item / approval: coordinator permission for the workspace dependency; recorded here.

## DEV-094 `secrets.age` is a real age v1 store (pgctl-only)
- Date / task: 2026-11-30 / D4-T04
- TS source: none. `deploy/` and `core-back/` have no age store; the design (`design/14-rust-port/07_deploy_engine_v2.md:261-271`) specifies one.
- What Rust does: `pgctl secrets` encrypts the `NAME=value` staging file to ASCII-armored age v1 with X25519 recipients and decrypts it in memory for provision/release (never writes plaintext on the target). Existing plaintext 0600 stores remain readable; `--secrets` accepts either. Identity/recipient paths are `AGE_IDENTITY_FILE`/`AGE_FILE` with `AGE_RECIPIENTS*`; `AGE_IDENTITY` covers CI.
- Item / approval: n/a — additive; the TS deployment keeps its own secret delivery.

## DEV-095 CRL enforcement and TLS material reload are opt-in Rust capabilities
- Date / task: 2026-11-30 / S-SEC / D4-T01
- TS source: `core-back/index.ts` builds one `tls.createServer` with no CRL and no reload.
- What Rust does: `pg-mtls` parses PEM/DER CRLs, rejects a revoked peer serial in the client and server verifiers (single-CRL default, `CrlPolicy::strict_chain` opt-in), and `ReloadableTlsMaterial` swaps the leaf/CA/CRL material atomically every `MTLS_RELOAD_SECONDS` (default 60) and on `SIGHUP`. `pgctl pki init/renew/revoke` publishes `crl.pem`; the systemd units deliver it as `LoadCredential=tls-crl` and set `MTLS_CRL_PATH=%d/tls-crl`. Without `MTLS_CRL_PATH` the behaviour is byte-for-byte TS (no CRL).
- Item / approval: n/a — additive hardening; expired-CRL enforcement is off by default because the 30-day CRL is re-signed only by `pki renew|revoke`.

## DEV-096 Object-storage provisioning is a first-class D5 target
- Date / task: 2026-11-30 / P1-T04
- TS source: `deploy/provisioners/objectStorageProvisioner.ts` + `deployObjectStorageDaemon()`.
- What Rust does: `pg-deploy-plan::object_storage` renders the pure plan and `pgctl provision --target object-storage` converges it through the same D5 executor (`plan|apply`, markers, readiness). Deviations: the release binary is `/opt/pg/current/bin/object-storage-daemon-rs` (release switch is the rollback), mTLS material is delivered through `LoadCredential` (never copied into the vault tree), the unit is `Type=notify` with journald, and the listener firewall rule is reported for `pgctl firewall` rather than written here. The KEK keyring is a credential file, never an env value.
- Item / approval: n/a — same host/ports/CNs; the daemon is the Rust implementation.

## DEV-097 D6 cutover/lab/stress tooling is implemented but not executed in this environment
- Date / task: 2026-11-30 / D6-T01/T02/T04
- What Rust does: `pgctl cutover plan|preflight|status|apply|rollback` implements the TS↔Rust switch (schema gate, backup proof, parity-ledger gate, staged release, canary core/edges, route-table switch, worker handover, live verification, automatic rollback, resumable state); `pgctl lab` ports the test-matrix document/gates and `pgctl stress` the 11 stress scenarios; `backend-rs/tools/lab/vm` boots three Debian 13 VMs on an isolated L2. A cutover and a multi-host run remain lab actions, so the route ledger stays `ported` (0 `live-rs`) until the live-shadow runner is green.
- Item / approval: n/a — tooling; D6-T04 (a real signed release per tag) is still a CI action.

## DEV-098 `wal-fetch` standalone reads S3 with an in-process SigV4 signer
- Date / task: 2026-11-30 / P9
- TS source: `deploy/backup-daemon/src/walFetchCli.ts` (every repository tier).
- What Rust does: local paths and `s3://bucket/prefix` (path or virtual addressing), SigV4 headers from the daemon env keys, bounded retries and the daemon exit-code mapping (0/1/2/3/4). The S3 object is fetched raw; a pg-native `wal/<target>/<file>.zst.enc` envelope still needs the daemon's `wal-fetch` subcommand for decryption/tier fallback. `curl` remains the transport (same as the daemon's S3 store); local mode needs no external tool.
- Item / approval: n/a — same repositories; the decryption path is unchanged.

## DEV-099 Reconciled refunds take a row lock and use the canonical system actor
- Date / task: 2026-11-30 / AUTO-20
- TS source: `engine/workers/RefundInquiry.ts:266-295` + `GovernanceExecution.ts:2823-2887`.
- What Rust does: `respond`/`fail` take `SELECT … FOR UPDATE` on the adjustment before the conditional state transition, so two concurrent resolutions cannot double-book; the actor is the disabled `system-drafter@payment-gateway.internal` user (never the legacy `SYSTEM_AUTOMATION` literal). Finalize still posts the normal refund scenario with `approval_request_id = NULL`; fail writes `REJECTED` and the audit row without a ledger entry.
- Item / approval: n/a — same observable states, shorter race window.

## DEV-100 Monitoring adapters match the same checks
- Date / task: 2026-11-30 / DEV-039 closure; rewritten 2026-11-30
- TS source: `engine/workers/{platform,backup,communication,objectStorage}MonitorChecks.ts`.
- What Rust does: registers the certificate (first PEM block only), backup (daemon `/v1/overview` over mTLS), communication (settings + encrypted secrets, same merge rules, including the `COMMUNICATION_ALERT` staff notices), object-storage (vault health + scrub/quarantine counts) and KYB-backlog checks. The address-only `PLATFORM_ALERT_SMS`/`PLATFORM_ALERT_EMAIL` fallback notices are now queued with the same `communication-alert:<day>:env-<channel>` event keys and Vault sealing; an unconfigured object vault is reported as unhealthy (TS registers the check too).
- Item / approval: n/a — same check ids, priorities, case keys and notices.

## DEV-101 Derived report-context samples tolerate legacy inputs
- Date / task: 2026-11-30 / DEV-089 closure
- TS source: `api/internal/admin.ts:9500-9556`, `CanonicalReportContext.ts:201-315`.
- What Rust does: the derived sources call the same canonical builder and PII masker; a non-UUID `sourceId` is treated as "no row" instead of surfacing PostgreSQL's cast error, and the attempt loader omits `payer_phone`/`payer_name` because those columns do not exist in schema.prisma (the TypeScript `loadAttempt` selects no payer columns either, so both sides return null). `REGULATORY_REPORT` decrypts the stored payload, `AML_CASE` loads the case, `PAYMENT_ATTEMPT` loads attempt/merchant/wallet, and the audit row is `REGULATORY_REPORT_SCHEMA_CONTEXT_SAMPLED`.
- Item / approval: n/a — parity for valid inputs.

## DEV-102 Additive loopback metrics endpoint (S-OPS-02)
- Date / task: 2026-11-30 / S-OPS-02
- TS source: none (the TS services have no `/metrics`).
- What Rust does: `pg-http::metrics` provides a lock-free Prometheus registry and a separate
  loopback-only listener (`METRICS_BIND`, disabled unless set, non-loopback refused). `core-rs` and
  the object-storage daemon serve `pg_core_*`/`pg_object_storage_*` request, duration, status-class
  and uptime series plus worker/leader/pool gauges. The edge and daemon wiring is in progress; the
  deploy observability plan owns the scrape jobs.
- Item / approval: n/a — additive; never exposed on the public listener.

## DEV-103 MinIO, backup-daemon, Nginx and observability D5 targets
- Date / task: 2026-11-30 / D5-T04/T07/T08
- TS source: `deploy/provisioners/{minio,backupEngine}Provisioner.ts`, `deploy/lib/{hostPlanner,certRenewal}.ts`, chapter 7 §9.
- What Rust does: `pgctl provision --target minio|backup-daemon|nginx|observability` renders and
  executes the same host plans (packages, units, files, TLS, certbot renewal, alert rules) through
  the D5 executor, with secrets resolved from the age/0600 store and delivered as systemd
  credentials. The plans are pure and secret-free; a missing certificate/key or an unmanaged binary
  fails closed (or is reported as unmanaged in fresh mode). `--target all` is plan-only.
- Item / approval: n/a — new deploy targets; a live multi-host run remains a lab action.

## DEV-104 Audit-chain head table (S-DB-14)
- Date / task: 2026-11-30 / S-DB-14
- TS source: `deploy/provisioners/auditAndLogDbProvisioner.ts`, `core-back/lib/storageEngine/outboxWorkers.ts` (AuditShipper).
- What Rust does: the audit database has a singleton `audit_chain_head` row; the chain trigger locks
  it `FOR UPDATE` (once per transaction) instead of scanning `audit_records` for the previous row.
  The hash formula, advisory lock `994001`, append-only guards and `verify_audit_chain()` are
  unchanged; `verify_audit_chain_head()` proves the cached tip. The Rust shipper inserts up to 500
  rows per transaction; the TS shipper stays row-by-row. The TS and Rust audit DDL renderers were
  updated to the head-aware trigger so a redeploy cannot silently revert it.
- Item / approval: n/a — same chain, O(1) tip read.

## DEV-105 SQL-only database integrity hardening (S-DB-06/S-DB-09)
- Date / task: 2026-11-30 / S-DB-06, S-DB-09
- TS source: `design/14-rust-port/04_database_v2.md` §3; `core-back/prisma/migrations`.
- What Rust does: one mirrored SQL-only migration adds the two retention BRIN indexes and a shared
  `pgw_touch_updated_at()` trigger plus `DEFAULT now()` to every mutable `updated_at` table (88
  tables). The trigger overwrites a client-supplied `updated_at` with `statement_timestamp()`; the
  seeder's historical INSERT values are unaffected, but a backdated UPDATE is no longer possible
  without the test-only `session_replication_role = replica` escape. `journal_*`/`audit_log` are
  excluded. Read-only audit SQL lives under `backend-rs/db/audits/`.
- Item / approval: n/a — S-DB-09; production backdating must use a controlled maintenance path.

## DEV-106 Sandbox reset keeps append-only operator-case history
- Date / task: 2026-11-30 / sandbox audit
- TS source: `core-back/api/internal/sandboxControl.ts:640`.
- What Rust does: `POST /sandbox/merchant/reset` and `/sandbox/admin/reset` no longer delete
  `operator_cases`/events (the schema-43 append-only trigger correctly refuses); the attempt FK
  clears the subject. Retained cases keep their `subject_key` uniqueness slot, so a fresh automated
  case with the same key is suppressed until the old case is resolved. TS deletes them.
- Item / approval: n/a — required by the append-only invariant; a future cleanup should resolve or
  detach instead of deleting.

## DEV-107 Sandbox reconciliation import is merchant-scoped
- Date / task: 2026-11-30 / sandbox audit
- TS source: `core-back/api/internal/sandboxControl.ts:1391` → `StatementIngestor`.
- What Rust does: the `MISSING_LOCALLY` scan filters `payment_attempts.merchant_id`, so a merchant
  importing a Fake Rails statement cannot see another merchant's references. The statement source is
  still generated merchant-scoped by Fake Rails. This is stricter than TS (no tenant predicate).
- Item / approval: n/a — security hardening.

## DEV-108 Release pipeline SBOM/signing and parity fixture
- Date / task: 2026-11-30 / D6-T04, P0-T11
- What Rust does: `.github/workflows/release.yml` + `scripts/release/*` build the deterministic
  archive, SBOM, minisign material and verify a tag release; `tools/parity/db-fixture*` ships a
  committed COMPACT dump/restore/checksum helper. The release workflow and the fixture restore are
  CI-only; no release tag or live cutover was run here.
- Item / approval: n/a — tooling.

## DEV-109 Post-finalize reporting is asynchronous
- Date / task: 2026-12-01 / P8-T03, checkout audit follow-up
- TS source: `DynamicRailEngine.evaluateReporting` (awaited before the confirm response).
- What Rust does: `PgReportingEvaluator` runs from a bounded Tokio task (8 permits) after the money
  commit; a full queue or a reporting failure is logged and never delays or fails the response. The
  drafts, payloads, idempotency locks and output generation match TS; the audit
  `REGULATORY_REPORT_DRAFTED` is written in the draft transaction (the TS worker writes it later).
- Item / approval: n/a — fail-open reporting, same final database state.

## DEV-110 Approved refunds use three short transactions
- Date / task: 2026-12-01 / AUTO-20 follow-up
- TS source: `GovernanceExecution.ts:executeRefundAdjustment`.
- What Rust does: (1) claim the adjustment atomically (`APPROVED -> EXECUTING`, `FOR UPDATE` on the
  attempt, refund/ceiling guards), (2) call the rail engine with the adjustment id outside any DB
  transaction, (3) finalize the ledger in a new transaction or mark the adjustment
  `ADJUSTMENT_REFUND_PENDING_RECONCILIATION` and schedule `REFUND_INQUIRY`. TS wraps the whole job
  in one Prisma transaction and schedules after it. A crash between phases leaves `EXECUTING` and
  the AUTO-20/reconciliation path; the gateway is never called twice for one claim.
- Item / approval: n/a — shorter locks, same money outcome; residual is the shared rail
  `refund_idempotent` contract.

## DEV-111 Shared Redis auth state with a bounded local fallback
- Date / task: 2026-12-01 / S-SEC hardening
- TS source: `core-back/lib/auth/{throttle,sharedState,revocations}.ts`.
- What Rust does: `pg-redis::AuthStateStore` with a Redis implementation and a bounded (20k) memory
  mirror. With `REDIS_URL` configured, counters/flags use Redis and fall back to the process copy on
  a runtime Redis error; revocations write the flag and the durable `session_revocations` row and
  read the flag first. With Redis unset the process store is authoritative. A Redis configured but
  unreachable at boot leaves the process store only until restart (TS retries per call).
- Item / approval: n/a — same keys/TTLs; availability fail-open is bounded by the durable MFA
  counter and revocation table.

## DEV-112 Cash-out commission netting and sandbox money parity
- Date / task: 2026-12-01 / AUTO-21, sandbox audit
- TS source: `GovernanceExecution.ts:executeCashout`, `commissionNetting.ts`.
- What Rust does: the admin and Sandbox cash-out paths share
  `pg_gov_exec::finance::net_commission_before_cashout` under the wallet advisory lock and one shard
  lock statement; the netting posting, `COMMISSION_NETTED` audit, dry-run proposal, currency filter
  and run-key idempotency match TS. Dry run remains the default (`COMMISSION_NETTING_DRY_RUN=true`).
  Sandbox refunds choose the ownership scenario and Sandbox chargebacks open the P1 HELD case and
  link the adjustment; a WON chargeback is not booked by the Sandbox route (remaining gap).
- Item / approval: n/a — same money semantics; the worker still has its own copy of the netting SQL.

## DEV-113 curve25519-dalek 4.x remains through age (RUSTSEC-2026-0620)
- Date / task: 2026-12-01 / dependency audit
- TS source: n/a (Rust dependency graph; TS uses `node:crypto`).
- What Rust does: `ed25519-dalek` (via `jsonwebtoken`/`russh`) now resolves to
  `curve25519-dalek` 5.1.0, which fixes RUSTSEC-2026-0620. The only remaining 4.1.3 consumer is
  `age` 0.11.5 → `x25519-dalek` 2.0.1, which uses x-only Montgomery multiplication — the advisory
  states that path is unaffected. `age` 0.12 would pull `x25519-dalek` 3 but also a newer `kem`
  crate that conflicts with the pinned `ml-kem`/`kem` versions in the tree, so the upgrade is a
  separate dependency change. The AVX-512 backend is never enabled (stable build, no
  `-C target-cpu=native`, no backend cfg). `deny.toml` records the advisory with this reason.
- Item / approval: n/a — no behaviour change; revisit when `age`/`kem` versions align.

## DEV-114 Object storage is refused per request, not at boot
- Date / task: 2026-12-01 / S-SEC/S-OPS object-storage guard
- TS source: `core-back/lib/objectStorageSdk/blobStore.ts:509-555` (`createBlobStore` throws at
  store construction; the SDK builds it once per process).
- What Rust does: `routes/object_store.rs::plan` implements the same precedence and refusals, but the
  routes call it per request (`configured_blob_store`/`open_with`) and answer the documented 503
  body instead of failing process boot. The worker runtime and the object-storage monitor degrade to
  DB-only / an unhealthy probe. `CORE_NODE_COUNT` is accepted when `CLUSTER_CORE_NODE_COUNT` is
  absent; `NODE_ENV`/flag comparisons are trimmed and case-insensitive (can only widen the guard);
  a node count of 0/NaN is treated as 1. The deploy plan now always emits
  `OBJECT_STORAGE_DAEMON_URL` (http/https by `OBJECT_STORAGE_ALLOW_INSECURE_HTTP`), matching TS.
- Item / approval: n/a — same refusal, earlier per request; no local fallback on a production or
  multi-node core.

## Deviation audit (2026-11-29)

Every section above was checked against the current tree and the TS/design source. The file has 111
sections for 110 IDs: DEV-059..DEV-062 have no section, and DEV-090 is used twice (synthetic-seeder
enrichment and the KYB byte source); the single DEV-090 row below covers both. `Status` is `closed`
when the claim is resolved or correctly recorded, `open` when a difference remains, and `stale` when
the text no longer describes the tree. After the audit, the unknown-path `501` fallback was removed
(DEV-004 is closed) and the backup instance lock gained an advisory guard against stale-takeover
races.

| ID | Category | Status | Note |
| :--- | :--- | :--- | :--- |
| DEV-001 | ACCEPTED | closed | `sha2`/`hmac`/`aes-gcm` replace aws-lc-rs; key sizes, AAD and wire formats are pinned by golden vectors. |
| DEV-002 | ACCEPTED | closed | `reqwest` uses `rustls-no-provider` plus the ring provider; the same TLS constraint as DEV-001. |
| DEV-003 | ACCEPTED | closed | The object-storage daemon returns the same 403 body from the handler after rustls verifies the client certificate. |
| DEV-004 | ACCEPTED | closed | Unknown paths return the Express 404 page; the prefix 501 fallback was removed. |
| DEV-005 | ACCEPTED | closed | The `SslMode` wrapper only maps URL semantics; `connect_options()` is tested. |
| DEV-006 | ACCEPTED | closed | All 28 worker classes are registered; the credential verifier, credential-aware route probe and backup/object-storage/communication/certificate monitor checks are wired (2026-11-30). |
| DEV-007 | ACCEPTED | closed | The 18 scenario names come from `LedgerPoster.ts`; the design text is stale. |
| DEV-008 | ACCEPTED | closed | The pure crate keeps FNV-1a; `pg-ledger::repair` binds approvals with the TypeScript SHA-256 plan hash. |
| DEV-009 | ACCEPTED | closed | `pg-ledger::repair::plan_shard_repair` now performs the full checkpoint and duplicate-sequence comparison from `DeepRow`. |
| DEV-010 | STALE | closed | `attempts_for_request` ignores the `Idempotency-Key` and matches the TS one-attempt POST rule. |
| DEV-011 | ACCEPTED | closed | Classification inspects the reqwest source chain; the external code and status stay the TS ones. |
| DEV-012 | ACCEPTED | closed | A bad core URL is a boot/config error; TS's per-request 502 is unreachable after startup validation. |
| DEV-013 | ACCEPTED | closed | `EgressConfig` uses the TS 30 s margin; only the unused `TokenCache` default differed. Jitter is deterministic. |
| DEV-014 | ACCEPTED | closed | `CookieDecision::Bearer` forwards the caller Authorization header verbatim. |
| DEV-015 | ACCEPTED | closed | UUID v4 supplies the CSPRNG bytes; prefixes, length, modulo and hashes are unchanged. |
| DEV-016 | ACCEPTED | closed | `exp` is checked against one supplied clock; `exp`/`iss`/`aud` presence and the channel check remain. |
| DEV-017 | STALE | closed | Transition codes match TS and no mounted route calls the helper. |
| DEV-018 | ADDED VALUE | closed | The group pre-check returns `409 ATTEMPT_GROUP_ALREADY_SUCCEEDED` before the write and the DB CHECK stays. |
| DEV-019 | STALE | closed | The mounted checkout resolver implements `EFFECTIVE_COST`, `STRICT_PRIORITY` and `WEIGHTED`; the pure crate stays weight-only. |
| DEV-020 | ACCEPTED | closed | `jsonwebtoken` enables the RustCrypto provider in `pg-domain-auth`; the same DEV-001 build constraint. |
| DEV-021 | ACCEPTED | closed | All 21 search providers are ported; only the design's "20 providers" text was stale. |
| DEV-022 | ACCEPTED | closed | `pg-compliance` now evaluates periods through `chrono-tz` (full IANA/DST); the fixed UTC+2 helper remains only for compatibility. |
| DEV-023 | ACCEPTED | closed | `xs:pattern` is translated into a bounded anchored `regex` (untranslatable patterns fail closed) and `xs:choice` enforces each child's occurrence bounds. |
| DEV-024 | ACCEPTED | closed | `spec_hash` now uses `sha2` + the JS number/key-order helpers; a golden parity test pins the TypeScript bytes. |
| DEV-025 | ACCEPTED | closed | Ports match `configSchema.ts`/`hostPlanner.ts`; 4010/4015 are the D2 coexistence listener. |
| DEV-026 | ACCEPTED | closed | Every key of `deploy.env.example` now has a typed home; `UNTYPED_ALLOW_LIST` is empty and `[extra]` is empty for the example (2026-11-30). |
| DEV-027 | ACCEPTED | closed | `services.edges.{admin,merchant,checkout}` mirror the three independent TS listeners. |
| DEV-028 | ACCEPTED | closed | External-database role keys are consumed and reported once as `IGNORED_ENV_KEY`; `DB_*` still wins. |
| DEV-029 | ACCEPTED | closed | The generated ledger is 1,154 ported, 0 deferred, 0 scaffold, 0 todo; no route is `live-rs` until the shadow deployment proves one. |
| DEV-030 | ACCEPTED | closed | `pgctl release build` still invokes deterministic system `tar`/`zstd`; a missing tool is a precondition error. |
| DEV-031 | ACCEPTED | open | The SSH runner is unit-tested through a scripted transport; a real host run remains a lab action. |
| DEV-032 | STALE | closed | `pgctl service install` resolves and uploads every `LoadCredential` file before installing the unit. |
| DEV-033 | ACCEPTED | closed | Coexistence remains core-only (4000/4005 beside 4010/4015); edges keep one listener per port. |
| DEV-034 | ACCEPTED | closed | `SO_REUSEPORT` listeners, the loopback readiness endpoint, `@next` units and the handoff executor are implemented; a live handoff rehearsal remains a lab action. |
| DEV-035 | ACCEPTED | closed | Generated enums carry quoted `sqlx(type_name = "\"...\"")` values so sqlx resolves CamelCase PostgreSQL types. |
| DEV-036 | ADDED VALUE | closed | `Worker::next_delay` shortens the outbox tick after a non-empty drain; the default interval is unchanged. |
| DEV-037 | STALE | closed | `apply_attempt_read_model_deltas` and `rebuild_attempt_read_models` write the `rm_*` projection in the relay transaction. |
| DEV-038 | ADDED VALUE | closed | Auto-repair uses a compare-and-set on `(current_balance, line_seq)` instead of `FOR UPDATE` plus a tail read. |
| DEV-039 | ACCEPTED | closed | The certificate, backup, communication, object-storage and KYB-backlog checks are registered by `worker_ports::monitoring` (2026-11-30). |
| DEV-040 | STALE | closed | `core-back/index.ts` and Rust both authenticate `auth/me`; Rust adds a `principal` object the portal ignores. |
| DEV-041 | ACCEPTED | closed | `MTLS_REQUIRED=false` is a development-only knob; the default is true and deploy never sets it. |
| DEV-042 | ACCEPTED | closed | mimalloc is the default feature and global allocator in all nine binaries. |
| DEV-043 | ACCEPTED | closed | The twin-cluster BL-1 setup is benchmark evidence, not a runtime difference. |
| DEV-044 | ACCEPTED | closed | Two P2028 timeouts at 128 posters are recorded baseline evidence for GAP-065. |
| DEV-045 | ACCEPTED | closed | The current Fake Rails default is 4104, matching TS; the 4100 value was a first-pass mistake. |
| DEV-046 | ACCEPTED | closed | Real TCP reset, any IANA zone, trusted-proxy limiter, optional TLS/mTLS and header redaction are implemented; HMAC control auth is additive. |
| DEV-047 | STALE | closed | The statement XLSX writes numeric amount and fee cells and inline strings elsewhere. |
| DEV-048 | ACCEPTED | open | The daemon still invokes the system `zstd` CLI (level 6, `-T0`); no zstd crate is in the workspace. |
| DEV-049 | ACCEPTED | closed (code) / lab | `pg-native`, `wal-g` and `barman` engines and the S3/SigV4 + SSH/rclone tiers are implemented; a live WAL-G/Barman host run remains a lab action. |
| DEV-050 | STALE | closed | The `pg_receivewal` supervisor, object blob copy, KEK escrow and drill decryption are implemented. |
| DEV-051 | ACCEPTED | open | One reqwest pool, no ETags, the sandbox headers/query and the TS cache-control behaviour remain. |
| DEV-052 | ACCEPTED | closed | All three edges forward, echo and log `x-request-id` with the structured access record; echoing is the chapter 2 contract. |
| DEV-053 | ACCEPTED | closed | Byte relay, flat express-5 query parsing, HEAD content-length, OPTIONS and all limiters are implemented; OPTIONS ordering and stream-log duration are minor. |
| DEV-054 | ADDED VALUE | closed | `API_KEY` with `apply: BODY` injects before serialization and refuses multipart/XML/text with `API_BODY_PLACEMENT_UNSUPPORTED`. |
| DEV-055 | ACCEPTED | closed | A credential CA now replaces the platform trust store (`tls_certs_only`); platform roots are merged only when no credential CA is set. |
| DEV-056 | ADDED VALUE | closed | Rotating refresh tokens are cached and sunk, and a forced 401 refresh keeps the newest token. |
| DEV-057 | ACCEPTED | closed | Path templates and the nested query compiler are now ported; only the boundary token and XML/text default content type differ. |
| DEV-058 | ACCEPTED | open | The token endpoint clears `allow_insecure_http` unless `allow_private_hosts` is set; 5xx retry matches TS. |
| DEV-059 | n/a | n/a | Numbering gap; no section exists. |
| DEV-060 | n/a | n/a | Numbering gap; no section exists. |
| DEV-061 | n/a | n/a | Numbering gap; no section exists. |
| DEV-062 | n/a | n/a | Numbering gap; no section exists. |
| DEV-063 | ACCEPTED | closed | Raw-SQL-only posting, scoped currency, Rust ids and CAS repair; the manual route and auto worker both write `GL_SHARD_REPAIRED` and annotate the case. |
| DEV-064 | ACCEPTED | closed | ECDSA P-256 chain, 90/825-day leaves, root-only trust anchor and a 30-day intermediate-signed CRL. |
| DEV-065 | ACCEPTED | closed | D5 knobs live in `[storage.*]` with top-level component aliases; the loader removes them before deserialising. |
| DEV-066 | ACCEPTED | closed | Internal-CA TLS with owner `verify-full`, app `verify-ca` behind PgBouncer and loopback `verify-ca`; per-role client certificates are issued. |
| DEV-067 | ADDED VALUE | closed | The PgBouncer userlist carries SCRAM-SHA-256 verifiers, never plaintext passwords. |
| DEV-068 | ACCEPTED | closed | One `/etc/pg-redis/redis.conf` (`users.acl`) plus an `ExecStart` drop-in on Debian and Arch. |
| DEV-069 | ACCEPTED | closed | PGDG is the default source; `io_method = auto` renders `worker` and re-renders from the probe. |
| DEV-070 | ACCEPTED | closed | Synchronous standbys stay opt-in and render `ANY 1 (...)` only when enabled. |
| DEV-071 | STALE | closed | Audit/log DDL lives in `db/audit` and `db/log` migrations, run by `core-rs migrate audit|log`. |
| DEV-072 | ACCEPTED | closed | `provision --execute` and `provision apply` converge through D5; `secrets.age` is an age v1 store (DEV-094). |
| DEV-073 | ACCEPTED | closed | The pgctl-owned PgBouncer unit keeps `KillSignal=SIGINT`/`Type=notify` and adds sandboxing. |
| DEV-074 | ADDED VALUE | closed | The stable `API_*` family covers errors TS leaves codeless; SSRF/refusal codes are unchanged. |
| DEV-075 | ADDED VALUE | closed | Per-step persistence, response retention, 3xx mapping and safe `to_number`/`to_int` are deliberate hardening. |
| DEV-076 | ACCEPTED | closed | Malformed ids return 404/400; replica-safe reads use `routes::common::read_pool` (2,000 ms lag or `x-pg-min-lsn`). |
| DEV-077 | ACCEPTED | closed | `worker_cursors` flow cursor, merchant-direct 409, slot wrap and non-2xx egress responses are implemented. |
| DEV-078 | ACCEPTED | closed | The cron uses `chrono-tz` (any IANA zone); notices use the injected address cipher by design. |
| DEV-079 | ACCEPTED | closed | A per-attempt `RailEngine` binds the pinned egress/credential ports over shared factories and caches. |
| DEV-080 | ACCEPTED | closed | `pg-guard::run_guard` joins the caller transaction and never commits; the route owns the boundary (same as DEV-083). |
| DEV-081 | ACCEPTED | closed | The dispatcher covers commerce, finance, compliance, storage and gateway; backup policy and platform setting stay route-level as in TS. |
| DEV-082 | ACCEPTED | closed | `lettre` (rustls SMTP) and `bcrypt` (cost 12) are workspace dependencies. |
| DEV-083 | ACCEPTED | closed | `GuardError` keeps `sqlstate` only to recognise 23505 for the concurrent replay. |
| DEV-084 | ADDED VALUE | closed | The shared cooldown uses one atomic Redis `SET NX PX`; the process-local map is used only without `REDIS_URL`. |
| DEV-085 | ACCEPTED | closed | Chrome resolution, ZIP assets and the admin transcript are wired; `SERVER_PDF` matches the TS 501 for that mode. |
| DEV-086 | STALE | closed | The tree has 53 migrations, including the retention purge and the SQL-only integrity hardening. |
| DEV-087 | ADDED VALUE | closed | Committed, checksummed seed snapshots and the complete synthetic seeder remove transcription drift. |
| DEV-088 | STALE | closed | `MockGatewayServer::start` binds a real 127.0.0.1 listener; `MockEgress` remains for in-process runs. |
| DEV-089 | ACCEPTED | closed | The derived `PAYMENT_ATTEMPT`/`AML_CASE`/`REGULATORY_REPORT` contexts are implemented with PII masking and audit (2026-11-30). |
| DEV-090 | ACCEPTED | closed | Seeder enrichment uses the first matching template channel and leaves append-only synthetic storage rows; KYB bytes are read through `storage_object_id`/`storage_key`. |
| DEV-091 | ACCEPTED | closed | The scheduled worker renders DOCX and custom XML through `pg_office`/`pg_compliance`; baseline XML/XLSX remains the fixed writer. |
| DEV-092 | ACCEPTED | closed | The AuditShipper is a cluster singleton with a lease that keeps a manual second shipper safe. |
| DEV-093 | ACCEPTED | closed | `rust_xlsxwriter` 0.104 keeps the exact decimal string until the cell boundary; money never uses `f64`. |
| DEV-094 | ADDED VALUE | closed | `secrets.age` is a real age v1 store; existing 0600 plaintext stores remain readable. |
| DEV-095 | ADDED VALUE | closed | CRL-aware verifiers and reloadable leaf/CA/CRL material are opt-in (`MTLS_CRL_PATH`/`MTLS_RELOAD_SECONDS`/SIGHUP); without them the behaviour is TS byte-for-byte. |
| DEV-096 | ACCEPTED | closed | Object storage is a first-class D5 target with `LoadCredential` mTLS material and a `Type=notify` unit. |
| DEV-097 | ACCEPTED | open (lab) | D6 cutover/lab/stress tooling is implemented; a live cutover and multi-host run remain lab actions. |
| DEV-098 | ACCEPTED | closed | `wal-fetch` supports local and S3 repositories with an in-process SigV4 signer and the daemon exit-code map. |
| DEV-099 | ADDED VALUE | closed | Reconciled refunds take a row lock and use the canonical disabled system actor; a failed resolution never double-books. |
| DEV-100 | ACCEPTED | closed | The address-only `PLATFORM_ALERT_*` fallback notices are queued with the TS key/format; staff notices and keyed cases are unchanged. |
| DEV-101 | ACCEPTED | closed | Derived report contexts tolerate legacy inputs and mask PII like TS. |
| DEV-102 | ADDED VALUE | closed | Loopback-only Prometheus metrics (`METRICS_BIND`) are additive; core, edges, Fake Rails, object storage and backup expose bounded series. |
| DEV-103 | ACCEPTED | closed | MinIO, backup-daemon, Nginx and observability are real D5 targets; `--target all` is plan-only. |
| DEV-104 | ACCEPTED | closed | The audit DB uses an O(1) head row; the hash formula, advisory lock and append-only guards are unchanged and the shipper batches 500 rows per transaction. |
| DEV-105 | ADDED VALUE | closed | The SQL-only integrity migration adds two BRIN indexes and the shared `updated_at` default/trigger on 88 mutable tables; the append-only/ledger tables are excluded. |
| DEV-106 | ADDED VALUE | closed | Sandbox reset preserves append-only operator-case history; a retained case can suppress a later automated case with the same subject key. |
| DEV-107 | ADDED VALUE | closed | Sandbox reconciliation import is merchant-scoped (stricter than TS, which has no tenant predicate). |
| DEV-108 | ACCEPTED | closed | Release SBOM/signing tooling and a committed parity fixture are present; no release tag or live restore was run in this environment. |
| DEV-109 | ACCEPTED | open | Reporting runs after the money commit in a bounded background task; the final database state matches TS. |
| DEV-110 | ACCEPTED | closed | Approved refunds use three short transactions; a crash between claim and gateway leaves `EXECUTING` to the AUTO-20 path and never double-refunds. |
| DEV-111 | ADDED VALUE | closed | Shared Redis auth state with a bounded memory fallback; a Redis configured but unreachable at boot leaves the process store until restart. |
| DEV-112 | ACCEPTED | open | Admin/Sandbox cash-out netting is shared and dry-run by default; a WON Sandbox chargeback is not booked (remaining gap). |
| DEV-113 | ACCEPTED | closed | `ed25519-dalek` uses curve25519-dalek 5.1.0; the remaining 4.x path is `age` → `x25519-dalek` (x-only, unaffected by RUSTSEC-2026-0620) and AVX-512 is never enabled; advisory recorded in `deny.toml`. |
| DEV-114 | ACCEPTED | closed | The shared object-storage selector refuses production/multi-node local disk per request (503) instead of at boot; worker/monitor degrade; the deploy plan always emits the daemon URL. |

