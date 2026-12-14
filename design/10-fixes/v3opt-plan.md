# Execution plan — selected v3opt changes only

Target `payment-gateway` master eede3063ef159e1c79776cd0126b5fc4353b514e (review/plan files may be present). Source a0079c4f..5da344c4. Every numbered section is one independent logical change and one commit, in order. Diffs below are the actual code, relative to repository root and cumulative. No other source material needed.

## Execution contract

1. **Stop and report on mismatch.** Check HEAD, status, applicable AGENTS.md, project-design/INDEX.md and relevant parts first. Preserve user files. If implementation, schema, tools, tests, patches or results differ from these instructions, stop with task number, command, actual result and blocker. No guessing, additional refactors, resolving rejects by hand, reverting other changes, merges, rebases or cherry-picks.
2. Before editing, record `BASE=$(git rev-parse HEAD)`, tool versions, DB fixture revision, command outputs, exit codes, skipped tests and failing test/lint names in a log outside the repo. Use an isolated seeded PostgreSQL 18 and Redis test environment (`PG_TEST_DATABASE_URL`, `DATABASE_URL` pointing to the same disposable DB, `PG_TEST_REDIS_URL`); never log credentials. In `backend-rs` run **each** of `cargo build --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`. Baseline the root migration Vitest command and repo gates too. Don't mistake a skipped DB test for verification.
3. For each task apply only that fenced diff via `git apply --check` then `git apply` (save just the fence contents with final newline outside repo). No file mode/ownership edits, no branch checkout of files. Run rustfmt only for touched Rust lines if needed. Include the required dated project-design/TRACKER.md entry and affected part (core API surface for reads, governance/compliance for seeds/auth, object-storage for GC/AV/bind, workers for notices, testing/benchmarks for pg-bench, schema/migrations for migration test). Describe only that task and its verification. Regenerate via `bun scripts/project-design/build.ts`; never manually edit generated output. Stop on unrelated generated churn.
4. Run the specified focused checks, then repeat baseline build, test, clippy and fmt and applicable AGENTS.md gates including `bun scripts/project-design/build.ts --check`, `bun scripts/project-design/check.ts`, `cargo run -p core-rs -- migrate lint`, `cargo run -p core-rs -- routes check` (Cargo commands from backend-rs). Compare **names and diagnostics**, not just counts. No new failures, warnings or skips. If a baseline failure blocks verifying this task, stop. Use the isolated DB for SQL parity checks; capture before/after results on equivalent fixtures, comparing logical rows, not random IDs/times. Never run destructive fixtures against shared data.
5. Before **and** after any hot-path change run existing applicable benchmarks on identical fixtures/configuration, including `scripts/run-benchmarks.sh` for storage; record commands, sample counts, throughput, p95/p99, errors, drops/cutoffs. Link creation and checkout page/initiate/confirm are the primary pg-bench workloads; don't attribute changes in those to unrelated admin jobs. For benchmark-tool changes compare fixed-rate and closed-loop runs against the same target, no server speed claims. Without a matching benchmark label gain **unmeasured**. Stop on regression or unavailable required benchmark.
6. Stage only task files and required documentation; check `git diff --cached --check` and `git diff --cached --summary`. Commit once for that change only after checks pass. After every commit verify `git diff --summary "$BASE" HEAD` has no `mode change` lines, `git diff --check "$BASE" HEAD` is clean, and status matches expectations. Report each hash and evidence. No deployment.

## Do not port

Everything outside the numbered patches is excluded. Specifically: all mode noise, ignores, source plans/history/generated docs, benchmark archive/pair scripts, WAL/checkpoint/SLRU defaults, sampler SQL/telemetry/CSV/tier/timestamp changes, cgroup replacement, RSS accounting; existing backup/PGOS1/daemon/RLS/grants/engine/role/token changes or reversions; search rewrites; **all** window totals, pagination/export changes except route summary reuse; remaining grouped dashboard, summary, sandbox, detail and parallel reads; approval UUID regression; gateway version, catalog, spec-import, rollback and probe rewrites; identity/vault/communication/password changes except template seed; settings save/restore, four-eyes, readiness, duplicate and case rewrites; legacy worker rename batching, sandbox sync/webhooks, schema creation rewrite; combined GC lock/read, whole-bucket map, lock reconciliation, release/delete changes; all notice recipient/template caches, channel and staff fanout rewrites, deadline stages, KYB expiry windows, unrelated test additions/deletions. Keep existing authority, validation, conflict keys, audit, outbox, tenancy and transaction boundaries. Do not import a source file wholesale.

## 01. Fix the migration tail assertion

Source `883f175d`. `LAST_MIGRATION`: from root run `bun --cwd tests run test:unit unit/migrations-contracts.test.ts`. The final directory must match the manifest and Rust history; retain all checks.

```diff
--- a/tests/unit/migrations-contracts.test.ts
+++ b/tests/unit/migrations-contracts.test.ts
@@ -21,7 +21,7 @@
         // migration fail CI even though every manifest entry was correct.
         expect(MIGRATION_NAMES.length).toBeGreaterThan(0);
         expect(MIGRATION_NAMES[0]).toBe("20261103000000_postgres18_init");
-        expect(LAST_MIGRATION).toBe("20261210010000_schema_version_49");
+        expect(LAST_MIGRATION).toBe("20261211140000_merchant_runtime_default_privileges");
         expect(MIGRATION_NAMES).toContain("20261203090000_system_finalization_runtime");

         const manifest = read("backend-rs/db/migrations.sha256").trim().split("\n");
```

## 02. Wait for the asynchronous token touch

Source `5da344c4`. `api_token_double_check_happy_path_and_failures`: `cargo test -p core-rs --test shell api_token_double_check_happy_path_and_failures -- --nocapture` on seeded DB. Verify the fresh token starts null, becomes non-null and negative cases still run.

```diff
--- a/backend-rs/bins/core-rs/tests/shell.rs
+++ b/backend-rs/bins/core-rs/tests/shell.rs
@@ -644,13 +644,20 @@
         principal.token_id.as_deref(),
         Some(fixture.token_id.to_string().as_str())
     );
-    // `lastUsedAt` is touched.
-    let last_used: Option<chrono::NaiveDateTime> =
-        sqlx::query_scalar("SELECT last_used_at FROM access_tokens WHERE id = $1")
+    // `lastUsedAt` is touched asynchronously (the authenticator spawns the update), so poll for
+    // it instead of racing the background task.
+    let mut last_used: Option<chrono::NaiveDateTime> = None;
+    for _ in 0..40 {
+        last_used = sqlx::query_scalar("SELECT last_used_at FROM access_tokens WHERE id = $1")
             .bind(fixture.token_id)
             .fetch_one(&state.pools.main)
             .await
             .expect("last used");
+        if last_used.is_some() {
+            break;
+        }
+        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
+    }
     assert!(last_used.is_some());

     // Unknown token (valid shape, no row).
```

## 03. Exclude held objects before paging

Source `32690e5d`. `run_gc_batch`: `cargo test -p core-rs admin_extras`. With 100 expired held objects and one free eligible object the candidate query must find the free one. With a second connection holding the parent FOR UPDATE, insert a holder then commit while GC waits: the subsequent read must prevent the claim. Verify legal hold, retention, claimed and unexpired exclusions. Never collapse the two reads inside the transaction.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs
@@ -1625,6 +1625,8 @@
                 gc_claim_token, staging_expires_at, gc_eligible_at, retain_until
            FROM storage_objects
           WHERE legal_hold = false AND gc_claim_token IS NULL
+            AND NOT EXISTS (SELECT 1 FROM storage_object_locks l
+                             WHERE l.object_id = storage_objects.id AND l.released_at IS NULL)
             AND ((status IN ('STAGING'::\"StorageObjectStatus\",
                              'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\",
                              'QUARANTINE_REJECTED'::\"StorageObjectStatus\")
@@ -1642,16 +1644,6 @@
         let id: Uuid = candidate.try_get("id").map_err(database_error)?;
         let bucket: String = candidate.try_get("bucket").map_err(database_error)?;
         let storage_key: String = candidate.try_get("storage_key").map_err(database_error)?;
-        let locks: i64 = sqlx::query_scalar(
-            "SELECT count(*) FROM storage_object_locks WHERE object_id = $1 AND released_at IS NULL",
-        )
-        .bind(id)
-        .fetch_one(&state.pools.main)
-        .await
-        .map_err(database_error)?;
-        if locks > 0 {
-            continue;
-        }
         let claim = Uuid::new_v4();
         let mut tx = state.pools.main.begin().await.map_err(database_error)?;
         let _ = sqlx::query("SELECT id FROM storage_objects WHERE id = $1 FOR UPDATE")
```

## 04. Guard CLEAN in the update

Source `32690e5d`. `apply_scan_verdict`, existing `AV_CLEAN_SQL`: `cargo test -p pg-workers object_storage`. In rollback fixtures expect affected rows 1 for eligible held, 0 for missing, unheld, claimed, rejected and purged. Recheck infected release/quarantine and promotion rollback on error. The holder subquery is a statement snapshot, not a lock.

```diff
--- a/backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs
+++ b/backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs
@@ -496,9 +496,13 @@
    SET status = 'ACTIVE', activated_at = $2, retain_until = $3, gc_eligible_at = NULL
  WHERE id = $1::uuid AND gc_claim_token IS NULL AND status <> 'QUARANTINE_REJECTED'";

-pub const AV_CLEAN_SQL: &str = "UPDATE storage_objects
+pub const AV_CLEAN_SQL: &str = "UPDATE storage_objects o
    SET av_scan_status = 'CLEAN', av_scanned_at = now(), av_signature = NULL
- WHERE id = $1::uuid AND gc_claim_token IS NULL";
+ WHERE o.id = $1::uuid AND o.gc_claim_token IS NULL
+   AND o.status NOT IN ('QUARANTINE_REJECTED'::\"StorageObjectStatus\",
+                        'PURGED'::\"StorageObjectStatus\")
+   AND EXISTS (SELECT 1 FROM storage_object_locks l
+                WHERE l.object_id = o.id AND l.released_at IS NULL)";

 pub const AV_RELEASE_LOCKS_SQL: &str = "UPDATE storage_object_locks
    SET released_at = now(), released_by_actor_id = 'av-scan-worker', release_reason = $2
@@ -765,32 +769,8 @@
         verdict: ScanVerdict,
     ) -> Result<(), WorkerError> {
         let mut tx = self.pool.begin().await.map_err(storage_error)?;
-        let current: Option<(String, Option<String>, i64)> = sqlx::query_as(
-            "SELECT o.status::text, o.gc_claim_token::text,
-                    (SELECT count(*)::bigint FROM storage_object_locks l
-                      WHERE l.object_id = o.id AND l.released_at IS NULL)
-               FROM storage_objects o WHERE o.id = $1::uuid",
-        )
-        .bind(object.id)
-        .fetch_optional(&mut *tx)
-        .await
-        .map_err(storage_error)?;
-        let Some((status, claim, active_locks)) = current else {
-            return Ok(()); // deleted meanwhile
-        };
-        if claim.is_some() {
-            return Ok(()); // the GC owns it; the AV worker must not interfere
-        }
         match verdict {
             ScanVerdict::Clean => {
-                if status == "QUARANTINE_REJECTED" || status == "PURGED" {
-                    return Ok(());
-                }
-                if active_locks == 0 {
-                    // `promoteInTx` refuses an object no domain record owns; the TypeScript transaction
-                    // then rolls the CLEAN verdict back, so the object stays PENDING and is retried.
-                    return Ok(());
-                }
                 let updated = sqlx::query(AV_CLEAN_SQL)
                     .bind(object.id)
                     .execute(&mut *tx)
@@ -803,6 +783,20 @@
                 self.promote(&mut tx, object.id).await?;
             }
             ScanVerdict::Infected { .. } => {
+                let current: Option<(String, Option<String>)> = sqlx::query_as(
+                    "SELECT status::text, gc_claim_token::text
+                       FROM storage_objects WHERE id = $1::uuid",
+                )
+                .bind(object.id)
+                .fetch_optional(&mut *tx)
+                .await
+                .map_err(storage_error)?;
+                let Some((status, claim)) = current else {
+                    return Ok(()); // deleted meanwhile
+                };
+                if claim.is_some() {
+                    return Ok(()); // the GC owns it; the AV worker must not interfere
+                }
                 if status == "QUARANTINE_REJECTED" {
                     return Ok(());
                 }
```

## 05. Promote using the locked object

Source `32690e5d`. `bind_object`/`promote_object`: `cargo test -p core-rs admin_writes`. Verify all three callers use a transaction; exercise first activation, rebind with a later floor, prior retention longer than all floors, released floors, pending AV, claimed/rejected objects and zero active locks (409). Verify rollback leaves neither lock nor activation. Pass the existing row, not a new state wrapper.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs
@@ -2004,7 +2004,7 @@
             || av_scan_status == "CLEAN"
             || av_scan_status == "NOT_REQUIRED");
     if should_promote {
-        promote_object(conn, object_id).await?;
+        promote_object(conn, object_id, &row).await?;
     } else if status == "STAGING" {
         sqlx::query(
             "UPDATE storage_objects SET status = 'QUARANTINE_PENDING_AV', gc_eligible_at = NULL,
@@ -2026,23 +2026,11 @@
 }

 /// `promoteInTx`: ACTIVE, the first activation stamped once, retention = max(policy, lock floors).
-async fn promote_object(conn: &mut PgConnection, object_id: Uuid) -> Result<(), ApiError> {
-    let row = sqlx::query(
-        "SELECT namespace::text AS namespace, status::text AS status, gc_claim_token,
-                activated_at, retain_until
-         FROM storage_objects WHERE id = $1::uuid",
-    )
-    .bind(object_id)
-    .fetch_optional(&mut *conn)
-    .await
-    .map_err(database_error)?
-    .ok_or_else(|| {
-        ApiError::new(
-            404,
-            "STORAGE_OBJECT_NOT_FOUND",
-            format!("StorageObject {object_id} not found"),
-        )
-    })?;
+async fn promote_object(
+    conn: &mut PgConnection,
+    object_id: Uuid,
+    row: &sqlx::postgres::PgRow,
+) -> Result<(), ApiError> {
     let namespace_raw: String = row.try_get("namespace").map_err(database_error)?;
     let status: String = row.try_get("status").map_err(database_error)?;
     let gc_claim: Option<Uuid> = row.try_get("gc_claim_token").map_err(database_error)?;
@@ -2071,21 +2059,6 @@
             format!("Object {object_id} is being collected"),
         ));
     }
-    let lock_count: i64 = sqlx::query_scalar(
-        "SELECT count(*)::bigint FROM storage_object_locks
-         WHERE object_id = $1::uuid AND released_at IS NULL",
-    )
-    .bind(object_id)
-    .fetch_one(&mut *conn)
-    .await
-    .map_err(database_error)?;
-    if lock_count == 0 {
-        return Err(ApiError::new(
-            409,
-            "STORAGE_OBJECT_HOLDER_REQUIRED",
-            format!("Object {object_id} cannot be activated without a domain-record lock"),
-        ));
-    }
     let namespace = namespace_by_name(&namespace_raw).ok_or_else(|| {
         ApiError::new(
             500,
@@ -2099,36 +2072,35 @@
     } else {
         Some(now + Duration::days(namespace.policy().default_retention_days))
     };
-    let mut max_retain = default_retain_until;
-    if let Some(existing) = retain_until {
-        if max_retain.is_none_or(|current| existing > current) {
-            max_retain = Some(existing);
-        }
-    }
-    let floors: Vec<Option<DateTime<Utc>>> = sqlx::query_scalar(
-        "SELECT retention_floor_until FROM storage_object_locks
-         WHERE object_id = $1::uuid AND released_at IS NULL",
-    )
-    .bind(object_id)
-    .fetch_all(&mut *conn)
-    .await
-    .map_err(database_error)?;
-    for floor in floors.into_iter().flatten() {
-        if max_retain.is_none_or(|current| floor > current) {
-            max_retain = Some(floor);
-        }
-    }
-    sqlx::query(
-        "UPDATE storage_objects SET status = 'ACTIVE', activated_at = COALESCE(activated_at, $2),
-                retain_until = $3, gc_eligible_at = NULL, updated_at = now()
-         WHERE id = $1::uuid",
+    // One statement promotes the object and computes the retention floor from the active locks:
+    // `GREATEST` ignores NULLs, so `max(retain_until, default, max(floor))` is the same choice
+    // the Rust loop made, and the `EXISTS` guard turns "no active lock" into zero rows affected
+    // (the caller maps that to the holder-required 409).
+    let promoted = sqlx::query(
+        "UPDATE storage_objects o
+            SET status = 'ACTIVE', activated_at = COALESCE(o.activated_at, $2),
+                retain_until = GREATEST(o.retain_until, $3,
+                    (SELECT max(l.retention_floor_until) FROM storage_object_locks l
+                      WHERE l.object_id = o.id AND l.released_at IS NULL)),
+                gc_eligible_at = NULL, updated_at = now()
+          WHERE o.id = $1::uuid
+            AND EXISTS (SELECT 1 FROM storage_object_locks l
+                         WHERE l.object_id = o.id AND l.released_at IS NULL)",
     )
     .bind(object_id)
     .bind(now)
-    .bind(max_retain)
+    .bind(default_retain_until)
     .execute(&mut *conn)
     .await
-    .map_err(database_error)?;
+    .map_err(database_error)?
+    .rows_affected();
+    if promoted == 0 {
+        return Err(ApiError::new(
+            409,
+            "STORAGE_OBJECT_HOLDER_REQUIRED",
+            format!("Object {object_id} cannot be activated without a domain-record lock"),
+        ));
+    }
     Ok(())
 }

```

## 06. Share grouped route health with export

Source `32690e5d`. `admin_gateways::route_health::route_summary` and `routes_summary_export`: `cargo test -p core-rs admin_`. Compare summary to export with zero rows, repeated rail/gateway pairs, paused and draining routes, null, expired and unexpired overrides. Check authorization and audit remain in export. Apply all fences in this section together.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_gateways.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_gateways.rs
@@ -50,7 +50,7 @@
 mod inquiries;
 mod pricing;
 mod rails;
-mod route_health;
+pub(crate) mod route_health;
 mod versions;

 use std::collections::BTreeMap;
```

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs
@@ -298,7 +298,10 @@
 }

 get_json!(summary, route_summary);
-async fn route_summary(state: &AppState, _request: &HttpRequest) -> Result<Value, ApiError> {
+pub(crate) async fn route_summary(
+    state: &AppState,
+    _request: &HttpRequest,
+) -> Result<Value, ApiError> {
     let status_rows = sqlx::query(
         "SELECT status::text AS key, count(*) AS count FROM rail_routes GROUP BY status",
     )
```

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs
@@ -968,93 +968,14 @@
     ]))
 }

-async fn route_summary(state: &AppState) -> Result<Value, ApiError> {
-    let by_status = count_by(
-        state,
-        "SELECT status::text AS key, count(*) AS count FROM rail_routes GROUP BY status",
-    )
-    .await?;
-    let rows = sqlx::query(
-        "SELECT health_state::text AS health_state, health_computed_state::text AS health_computed_state,
-                health_override_state::text AS health_override_state,
-                health_override_expires_at
-           FROM rail_routes",
-    )
-    .fetch_all(&state.pools.main)
-    .await
-    .map_err(database_error)?;
-    let now = Utc::now();
-    let mut by_health: Map<String, Value> = Map::new();
-    for row in &rows {
-        let mut value = Map::new();
-        value.insert(
-            "healthState".to_owned(),
-            Value::String(col_text(row, "health_state")?),
-        );
-        value.insert(
-            "healthComputedState".to_owned(),
-            Value::String(col_text(row, "health_computed_state")?),
-        );
-        value.insert(
-            "healthOverrideState".to_owned(),
-            col_opt_text(row, "health_override_state")?.map_or(Value::Null, Value::String),
-        );
-        value.insert("healthOverrideExpiresAt".to_owned(), {
-            let expires: Option<NaiveDateTime> = row
-                .try_get("health_override_expires_at")
-                .map_err(database_error)?;
-            expires.map_or(Value::Null, |value| {
-                Value::String(date_iso(value.and_utc()))
-            })
-        });
-        let health = effective_health(&value, now);
-        let entry = by_health.get(&health).and_then(Value::as_i64).unwrap_or(0);
-        by_health.insert(health, Value::from(entry + 1));
-    }
-    let pair_rows =
-        sqlx::query("SELECT rail_id, gateway_id FROM rail_routes GROUP BY rail_id, gateway_id")
-            .fetch_all(&state.pools.main)
-            .await
-            .map_err(database_error)?;
-    let total: i64 = sqlx::query("SELECT count(*) FROM rail_routes")
-        .fetch_one(&state.pools.main)
-        .await
-        .map_err(database_error)?
-        .get(0);
-    Ok(object(vec![
-        ("total", Value::from(total)),
-        ("byStatus", Value::Object(by_status.clone())),
-        ("byHealth", Value::Object(by_health.clone())),
-        ("railGatewayPairs", Value::from(pair_rows.len())),
-        (
-            "active",
-            by_status.get("ACTIVE").cloned().unwrap_or(Value::from(0)),
-        ),
-        (
-            "paused",
-            by_status.get("PAUSED").cloned().unwrap_or(Value::from(0)),
-        ),
-        (
-            "draining",
-            by_status.get("DRAINING").cloned().unwrap_or(Value::from(0)),
-        ),
-        (
-            "openBreaker",
-            by_health
-                .get("OPEN_BREAKER")
-                .cloned()
-                .unwrap_or(Value::from(0)),
-        ),
-    ]))
-}
-
 /// `GET /internal/admin/routes/summary/export` (`admin.ts:16432`).
 pub(crate) async fn routes_summary_export(
     state: &AppState,
     request: &HttpRequest,
     principal: Option<&Principal>,
 ) -> Result<Value, ApiError> {
-    let summary = route_summary(state).await?;
+    let summary =
+        crate::routes::admin_gateways::route_health::route_summary(state, request).await?;
     let allowed = [
         "ROUTE_SCOPE_VERIFIED",
         "STATUS_HEALTH_REVIEWED",
```

## 07. Join route labels and override setter

Source `32690e5d`. `route_health`: `cargo test -p core-rs admin_gateways`. Verify absent route is 404, required labels fail closed on missing parent, null rail name and absent setter stay null, populated email and samples/events match. Check no extra per-label queries.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs
@@ -461,15 +461,22 @@
 async fn route_health(state: &AppState, request: &HttpRequest) -> Result<Value, ApiError> {
     let id = uuid_param(request, "id", 1)?;
     let route = sqlx::query(
-        "SELECT id, rail_id, gateway_id, health_state::text AS health_state,
-                health_computed_state::text AS health_computed_state, health_computed_reason,
-                health_computed_at, health_override_state::text AS health_override_state,
-                health_override_reason, health_override_set_at, health_override_set_by,
-                health_override_expires_at, health_override_approval_id, health_reason,
-                health_changed_at, health_consecutive_failures, health_probe_successes,
-                health_probe_failures, health_last_probe_at, health_next_probe_at
-           FROM rail_routes
-          WHERE id = $1",
+        "SELECT rr.id, rr.rail_id, rr.gateway_id, rr.health_state::text AS health_state,
+                rr.health_computed_state::text AS health_computed_state,
+                rr.health_computed_reason, rr.health_computed_at,
+                rr.health_override_state::text AS health_override_state,
+                rr.health_override_reason, rr.health_override_set_at, rr.health_override_set_by,
+                rr.health_override_expires_at, rr.health_override_approval_id, rr.health_reason,
+                rr.health_changed_at, rr.health_consecutive_failures, rr.health_probe_successes,
+                rr.health_probe_failures, rr.health_last_probe_at, rr.health_next_probe_at,
+                r.code AS rail_code, r.name_en AS rail_name_en,
+                g.code AS gateway_code, g.name AS gateway_name,
+                u.email AS override_set_by_email
+           FROM rail_routes rr
+           LEFT JOIN rails r ON r.id = rr.rail_id
+           LEFT JOIN gateways g ON g.id = rr.gateway_id
+           LEFT JOIN users u ON u.id = rr.health_override_set_by
+          WHERE rr.id = $1",
     )
     .bind(id)
     .fetch_optional(&state.pools.main)
@@ -477,32 +484,13 @@
     .map_err(common::database_error)?
     .ok_or_else(|| not_found("ROUTE_NOT_FOUND", "The route does not exist"))?;

-    let rail_id = col_uuid(&route, "rail_id")?;
-    let gateway_id = col_uuid(&route, "gateway_id")?;
-    let rail = sqlx::query("SELECT code, name_en FROM rails WHERE id = $1")
-        .bind(Uuid::parse_str(&rail_id).unwrap_or_default())
-        .fetch_optional(&state.pools.main)
-        .await
-        .map_err(common::database_error)?
-        .ok_or_else(ApiError::server_error)?;
-    let gateway = sqlx::query("SELECT code, name FROM gateways WHERE id = $1")
-        .bind(Uuid::parse_str(&gateway_id).unwrap_or_default())
-        .fetch_optional(&state.pools.main)
-        .await
-        .map_err(common::database_error)?
-        .ok_or_else(ApiError::server_error)?;
-
     let override_set_by = col_opt_uuid(&route, "health_override_set_by")?;
+    // The TS include asks for `{ email, name }`; `users` has no `name` column, so the email is the
+    // only usable label (documented deviation).
     let override_set_by_name = match &override_set_by {
-        // The TS include asks for `{ email, name }`; `users` has no `name` column, so the email is
-        // the only usable label (documented deviation).
-        Some(user_id) => sqlx::query("SELECT email FROM users WHERE id = $1")
-            .bind(Uuid::parse_str(user_id).unwrap_or_default())
-            .fetch_optional(&state.pools.main)
-            .await
-            .map_err(common::database_error)?
-            .and_then(|row| col_opt_text(&row, "email").ok().flatten())
-            .map_or(Value::Null, Value::String),
+        Some(_) => {
+            col_opt_text(&route, "override_set_by_email")?.map_or(Value::Null, Value::String)
+        }
         None => Value::Null,
     };

@@ -652,18 +640,18 @@
         (
             "rail",
             object(vec![
-                ("code", Value::String(col_text(&rail, "code")?)),
+                ("code", Value::String(col_text(&route, "rail_code")?)),
                 (
                     "name",
-                    col_opt_text(&rail, "name_en")?.map_or(Value::Null, Value::String),
+                    col_opt_text(&route, "rail_name_en")?.map_or(Value::Null, Value::String),
                 ),
             ]),
         ),
         (
             "gateway",
             object(vec![
-                ("code", Value::String(col_text(&gateway, "code")?)),
-                ("name", Value::String(col_text(&gateway, "name")?)),
+                ("code", Value::String(col_text(&route, "gateway_code")?)),
+                ("name", Value::String(col_text(&route, "gateway_name")?)),
             ]),
         ),
         (
```

## 08. Combine gated merchant queue counts

Source `32690e5d`. `detail`: `cargo test -p core-rs merchants_list_and_detail`. Check both counts against direct SQL with open/closed disputes, pending/processed cashouts and unrelated merchant. Without finance access neither query nor values should appear.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs
@@ -767,14 +767,22 @@
             "metrics".to_owned(),
             Value::Array(load_metrics(pool, merchant_id).await?),
         );
-        out.insert(
-            "openDisputes".to_owned(),
-            Value::from(count_open_disputes(pool, merchant_id).await?),
-        );
-        out.insert(
-            "pendingCashouts".to_owned(),
-            Value::from(count_pending_cashouts(pool, merchant_id).await?),
-        );
+        // One statement for the two queue counters the merchant header shows.
+        let (open_disputes, pending_cashouts): (i64, i64) = sqlx::query_as(
+            "SELECT
+                (SELECT count(*) FROM disputes d
+                   JOIN payment_attempts pa ON pa.id = d.attempt_id
+                  WHERE pa.merchant_id = $1
+                    AND d.status::text IN ('OPENED', 'EVIDENCE_REQUESTED', 'EVIDENCE_SUBMITTED')),
+                (SELECT count(*) FROM cashout_requests
+                  WHERE merchant_id = $1 AND state::text IN ('PENDING', 'PROCESSING'))",
+        )
+        .bind(merchant_id)
+        .fetch_one(pool)
+        .await
+        .map_err(common::database_error)?;
+        out.insert("openDisputes".to_owned(), Value::from(open_disputes));
+        out.insert("pendingCashouts".to_owned(), Value::from(pending_cashouts));
     }

     Ok(json!({ "merchant": Value::Object(out) }))
@@ -1273,28 +1281,6 @@
         .collect()
 }

-async fn count_open_disputes(pool: &PgPool, merchant_id: uuid::Uuid) -> Result<i64, ApiError> {
-    sqlx::query_scalar(
-        "SELECT count(*) FROM disputes d JOIN payment_attempts pa ON pa.id = d.attempt_id \
-         WHERE pa.merchant_id = $1 AND d.status::text IN ('OPENED', 'EVIDENCE_REQUESTED', 'EVIDENCE_SUBMITTED')",
-    )
-    .bind(merchant_id)
-    .fetch_one(pool)
-    .await
-    .map_err(common::database_error)
-}
-
-async fn count_pending_cashouts(pool: &PgPool, merchant_id: uuid::Uuid) -> Result<i64, ApiError> {
-    sqlx::query_scalar(
-        "SELECT count(*) FROM cashout_requests WHERE merchant_id = $1 \
-         AND state::text IN ('PENDING', 'PROCESSING')",
-    )
-    .bind(merchant_id)
-    .fetch_one(pool)
-    .await
-    .map_err(common::database_error)
-}
-
 // ---------------------------------------------------------------- helpers

 fn parse_uuid(raw: &str) -> Result<uuid::Uuid, ApiError> {
```

## 09. Count token CIDRs in the token summary snapshot

Source `32690e5d`. `access_tokens_summary_value`: `cargo test -p core-rs admin_commerce`. Compare all six counters to direct counts for empty tables, two CIDRs per restricted token, expired and revoked tokens. One SELECT, no row-multiplying join.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_commerce/summaries.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_commerce/summaries.rs
@@ -362,17 +362,15 @@
                 count(*) FILTER (
                     WHERE revoked_at IS NULL AND expires_at <= $1
                 )::bigint AS expired,
-                count(*) FILTER (WHERE ip_whitelist_enabled)::bigint AS ip_restricted
+                count(*) FILTER (WHERE ip_whitelist_enabled)::bigint AS ip_restricted,
+                (SELECT count(*)::bigint FROM access_token_ips) AS ip_cidrs
          FROM access_tokens",
     )
     .bind(now)
     .fetch_one(pool)
     .await
     .map_err(common::database_error)?;
-    let ip_cidrs: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM access_token_ips")
-        .fetch_one(pool)
-        .await
-        .map_err(common::database_error)?;
+    let ip_cidrs: i64 = common::i64_of(&row, "ip_cidrs")?;
     Ok(json!({
         "total": common::i64_of(&row, "total")?,
         "active": common::i64_of(&row, "active")?,
```

## 10. Batch on-demand evolution defaults

Source `32690e5d`. `ensure_evolution_seeded`: `cargo test -p core-rs evolution`. Seed twice and concurrently. Verify builtin keys unique, schema/default JSON (including JSON null), scopes, labels and versions match; existing operator overrides and renamed slug settings win. Keep legacy migration and policy statements verbatim.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_evolution.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_evolution.rs
@@ -376,27 +376,78 @@
     }
 }

+const FLAG_DEFAULTS: &[(&str, &str, bool)] = &[
+    (
+        "async_inbound_v2",
+        "Queue inbound callbacks asynchronously with HTTP 202 acknowledgment",
+        false,
+    ),
+    (
+        "sse_ring_buffer_v2",
+        "Enable 15-minute Last-Event-ID ring buffer replay on checkout SSE",
+        true,
+    ),
+    (
+        "api_tokens_v2_default",
+        "Allow v2 HMAC API tokens with public_id lookup and event:read scope",
+        true,
+    ),
+    (
+        "arabic_fts_search",
+        "Enable Arabic diacritic & alef normalization in global search",
+        true,
+    ),
+];
+
 /// Idempotently seed built-in `config_definitions`, `worker_controls`, and default Evolution
 /// `feature_flags`, `retry_policies`, and `sla_policies` on demand.
 async fn ensure_evolution_seeded(pool: &PgPool) -> Result<(), ApiError> {
     let registry = ConfigRegistry::builtin();
-    for def in registry.definitions() {
-        let scopes: Vec<String> = def.scopes.iter().map(|s| s.as_str().to_owned()).collect();
-        let sensitivity = match def.sensitivity {
-            pg_config::ConfigSensitivity::Public => "public",
-            pg_config::ConfigSensitivity::Internal => "internal",
-            pg_config::ConfigSensitivity::Secret => "secret",
-        };
-        let reload_mode = match def.reload_mode {
-            pg_config::ConfigReloadMode::Live => "live",
-            pg_config::ConfigReloadMode::Restart => "restart",
-        };
-        let labels = json!({ "en": def.label_en, "ar": def.label_ar });
+    // One statement for every registry definition (one upsert per definition before). The rows
+    // are JSON, so a single `jsonb_to_recordset` binds them all and the conflict clause is
+    // unchanged.
+    let definitions: Vec<Value> = registry
+        .definitions()
+        .into_iter()
+        .map(|def| {
+            let scopes: Vec<String> = def.scopes.iter().map(|s| s.as_str().to_owned()).collect();
+            let sensitivity = match def.sensitivity {
+                pg_config::ConfigSensitivity::Public => "public",
+                pg_config::ConfigSensitivity::Internal => "internal",
+                pg_config::ConfigSensitivity::Secret => "secret",
+            };
+            let reload_mode = match def.reload_mode {
+                pg_config::ConfigReloadMode::Live => "live",
+                pg_config::ConfigReloadMode::Restart => "restart",
+            };
+            json!({
+                "key": def.key.as_str(),
+                "schema_json": def.schema_json,
+                "scopes": scopes,
+                "default_json": def.default_json,
+                "sensitivity": sensitivity,
+                "requires_approval": def.requires_approval.as_deref(),
+                "reload_mode": reload_mode,
+                "owner_team": def.owner_team.as_str(),
+                "labels_json": { "en": def.label_en, "ar": def.label_ar },
+                "definition_version": def.definition_version,
+            })
+        })
+        .collect();
+    if !definitions.is_empty() {
         sqlx::query(
             "INSERT INTO config_definitions (
                 key, schema_json, scopes, default_json, sensitivity, requires_approval,
                 reload_mode, owner_team, labels_json, definition_version
-             ) VALUES ($1, $2::jsonb, $3, $4::jsonb, $5, $6, $7, $8, $9::jsonb, $10)
+             )
+             SELECT key, COALESCE(schema_json, 'null'::jsonb), scopes,
+                    COALESCE(default_json, 'null'::jsonb), sensitivity, requires_approval,
+                    reload_mode, owner_team, labels_json, definition_version
+               FROM jsonb_to_recordset($1::jsonb) AS x(
+                    key text, schema_json jsonb, scopes text[], default_json jsonb,
+                    sensitivity text, requires_approval text, reload_mode text, owner_team text,
+                    labels_json jsonb, definition_version integer)
+              ORDER BY key
              ON CONFLICT (key) DO UPDATE SET
                 schema_json = EXCLUDED.schema_json,
                 scopes = EXCLUDED.scopes,
@@ -407,16 +458,7 @@
                 owner_team = EXCLUDED.owner_team,
                 labels_json = EXCLUDED.labels_json",
         )
-        .bind(def.key.as_str())
-        .bind(def.schema_json.clone())
-        .bind(&scopes)
-        .bind(def.default_json.clone())
-        .bind(sensitivity)
-        .bind(def.requires_approval.as_deref())
-        .bind(reload_mode)
-        .bind(def.owner_team.as_str())
-        .bind(labels)
-        .bind(def.definition_version)
+        .bind(Value::Array(definitions))
         .execute(pool)
         .await
         .map_err(database_error)?;
@@ -448,51 +490,47 @@
             .map_err(database_error)?;
     }

-    for (name, interval_ms, batch_size, concurrency) in WORKER_DEFAULTS {
+    // One statement for the default worker rows (one upsert per worker before).
+    if !WORKER_DEFAULTS.is_empty() {
+        let workers: Vec<Value> = WORKER_DEFAULTS
+            .iter()
+            .map(|(name, interval_ms, batch_size, concurrency)| {
+                json!({
+                    "name": name,
+                    "interval_ms": interval_ms,
+                    "batch_size": batch_size,
+                    "concurrency": concurrency,
+                })
+            })
+            .collect();
         sqlx::query(
-            "INSERT INTO worker_controls (name, enabled, interval_ms, batch_size, concurrency, dry_run, version)
-             VALUES ($1, true, $2, $3, $4, false, 1)
+            "INSERT INTO worker_controls
+                 (name, enabled, interval_ms, batch_size, concurrency, dry_run, version)
+             SELECT name, true, interval_ms, batch_size, concurrency, false, 1
+               FROM jsonb_to_recordset($1::jsonb) AS x(
+                    name text, interval_ms integer, batch_size integer, concurrency integer)
              ON CONFLICT (name) DO NOTHING",
         )
-        .bind(*name)
-        .bind(*interval_ms)
-        .bind(*batch_size)
-        .bind(*concurrency)
+        .bind(Value::Array(workers))
         .execute(pool)
         .await
         .map_err(database_error)?;
     }

-    for (key, desc, enabled) in [
-        (
-            "async_inbound_v2",
-            "Queue inbound callbacks asynchronously with HTTP 202 acknowledgment",
-            false,
-        ),
-        (
-            "sse_ring_buffer_v2",
-            "Enable 15-minute Last-Event-ID ring buffer replay on checkout SSE",
-            true,
-        ),
-        (
-            "api_tokens_v2_default",
-            "Allow v2 HMAC API tokens with public_id lookup and event:read scope",
-            true,
-        ),
-        (
-            "arabic_fts_search",
-            "Enable Arabic diacritic & alef normalization in global search",
-            true,
-        ),
-    ] {
+    // One statement for the default feature flags (one upsert per flag before).
+    let defaults: Vec<Value> = FLAG_DEFAULTS
+        .iter()
+        .map(|(key, desc, enabled)| json!({ "key": key, "description": desc, "enabled": enabled }))
+        .collect();
+    if !defaults.is_empty() {
         sqlx::query(
             "INSERT INTO feature_flags (key, description, enabled, rules_json, version)
-             VALUES ($1, $2, $3, '{}'::jsonb, 1)
+             SELECT key, description, enabled, '{}'::jsonb, 1
+               FROM jsonb_to_recordset($1::jsonb) AS x(
+                    key text, description text, enabled boolean)
              ON CONFLICT (key) DO NOTHING",
         )
-        .bind(key)
-        .bind(desc)
-        .bind(enabled)
+        .bind(Value::Array(defaults))
         .execute(pool)
         .await
         .map_err(database_error)?;
```

## 11. Batch default regulatory bindings

Source `5da344c4`. `ensure_baseline_reporting_schemas`: `cargo test -p core-rs admin_aml`. Fresh, partially seeded, repeated and concurrent runs must retain custom bindings, install missing ones once and preserve schema hashes. Force a binding failure in a disposable DB and verify inserted schemas roll back. Preserve advisory transaction lock.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs
@@ -6429,6 +6429,7 @@
     .map_err(crate::routes::common::database_error)?
     .into_iter()
     .collect();
+    let mut bindings = Vec::with_capacity(seeds.len());
     for seed in seeds {
         let mut schema_id = existing.get(&seed.seed_key).copied();
         if schema_id.is_none() {
@@ -6479,20 +6480,28 @@
         let Some(schema_id) = schema_id else {
             return Err(ApiError::server_error());
         };
+        bindings.push(json!({
+            "id": pg_types::new_v7().to_string(),
+            "authority": seed.authority,
+            "report_type": seed.report_type,
+            "report_code": seed.report_code,
+            "format": seed.format,
+            "schema_id": schema_id.to_string(),
+        }));
+    }
+    if !bindings.is_empty() {
         sqlx::query(
             "INSERT INTO regulatory_schema_default_bindings \
              (id, created_at, updated_at, authority, report_type, report_code, format, schema_id) \
-             VALUES ($1::uuid, $2, $2, $3, $4::text::\"ReportingType\", $5, \
-                     $6::text::\"ReportOutputFormat\", $7::uuid) \
+             SELECT x.id::uuid, $1, $1, x.authority, x.report_type::text::\"ReportingType\", \
+                    x.report_code, x.format::text::\"ReportOutputFormat\", x.schema_id::uuid \
+               FROM jsonb_to_recordset($2::jsonb) AS x( \
+                    id text, authority text, report_type text, report_code text, format text, \
+                    schema_id text) \
              ON CONFLICT (authority, report_type, report_code, format) DO NOTHING",
         )
-        .bind(pg_types::new_v7())
         .bind(now_naive())
-        .bind(&seed.authority)
-        .bind(&seed.report_type)
-        .bind(&seed.report_code)
-        .bind(&seed.format)
-        .bind(schema_id)
+        .bind(Value::Array(bindings))
         .execute(&mut *tx)
         .await
         .map_err(crate::routes::common::database_error)?;
```

## 12. Batch auth templates

Source `32690e5d`. `ensure_communication_templates`: `cargo test -p core-rs merchant`. Expect 16 rows including Arabic and English, one INSERT per invocation. On an empty isolated template table, seed twice, compare code/channel/language, subject (including NULL), body, confidentiality, active and version, verify a preexisting edited row is unchanged, and check rollback/retry on a caller transaction where available.

```diff
--- a/backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs
+++ b/backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs
@@ -2052,27 +2052,39 @@
     connection: &mut PgConnection,
     now: DateTime<Utc>,
 ) -> Result<(), ApiError> {
-    for (code, channel, subject, en, ar) in AUTH_TEMPLATES {
-        for (lang, body) in [("EN", en), ("AR", ar)] {
-            let sql = format!(
-                "INSERT INTO notification_templates
-                   (id, created_at, updated_at, code, channel, lang, subject_template, body_template,
-                    confidentiality_class, version, active)
-                 VALUES ($1, $2, $2, $3, '{channel}'::\"NotificationChannel\",
-                         '{lang}'::\"NotificationLang\", $4, $5, 'INTERNAL'::\"ConfidentialityClass\", 1, TRUE)
-                 ON CONFLICT (code, channel, lang, version) DO NOTHING"
-            );
-            sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
-                .bind(pg_types::new_v7())
-                .bind(now.naive_utc())
-                .bind(code)
-                .bind(subject)
-                .bind(body)
-                .execute(&mut *connection)
-                .await
-                .map_err(crate::routes::common::database_error)?;
-        }
-    }
+    // One statement for all sixteen rows (an insert per language before): the rows travel as
+    // JSON through `jsonb_to_recordset` and the conflict clause is unchanged.
+    let rows: Vec<Value> = AUTH_TEMPLATES
+        .iter()
+        .flat_map(|(code, channel, subject, en, ar)| {
+            [("EN", *en), ("AR", *ar)].map(move |(lang, body)| {
+                json!({
+                    "id": pg_types::new_v7().to_string(),
+                    "code": code,
+                    "channel": channel,
+                    "lang": lang,
+                    "subject": subject,
+                    "body": body,
+                })
+            })
+        })
+        .collect();
+    sqlx::query(
+        "INSERT INTO notification_templates
+           (id, created_at, updated_at, code, channel, lang, subject_template, body_template,
+            confidentiality_class, version, active)
+         SELECT r.id, $2, $2, r.code, r.channel::\"NotificationChannel\",
+                r.lang::\"NotificationLang\", r.subject, r.body,
+                'INTERNAL'::\"ConfidentialityClass\", 1, TRUE
+           FROM jsonb_to_recordset($1::jsonb) AS r(
+                id uuid, code text, channel text, lang text, subject text, body text)
+         ON CONFLICT (code, channel, lang, version) DO NOTHING",
+    )
+    .bind(Value::Array(rows))
+    .bind(now.naive_utc())
+    .execute(&mut *connection)
+    .await
+    .map_err(crate::routes::common::database_error)?;
     Ok(())
 }

```

## 13. Batch merchant KYB templates

Source `32690e5d`. `queue_kyb_notification` and new `ensure_kyb_templates`: `cargo test -p core-rs onboarding`. Expect 20 rows and no extra pool lease during recipient reads. On an empty isolated template table, seed twice, compare code/channel/language, subject (including NULL), body, confidentiality, active and version, verify a preexisting edited row is unchanged, and check rollback/retry on a caller transaction where available.

```diff
--- a/backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs
+++ b/backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs
@@ -3027,6 +3027,41 @@
     format!("*******{tail}")
 }

+/// Ensure the code-owned KYB templates (five codes × two channels × two languages) exist.
+///
+/// One statement for all twenty rows (an insert per row before); the rows travel as JSON through
+/// `jsonb_to_recordset` and the conflict clause is unchanged.
+async fn ensure_kyb_templates(connection: &mut PgConnection) -> Result<(), ApiError> {
+    let rows: Vec<Value> = KYB_TEMPLATES
+        .iter()
+        .map(|(template_code, channel, lang, subject, body)| {
+            json!({
+                "id": pg_types::new_v7().to_string(),
+                "code": template_code,
+                "channel": channel,
+                "lang": lang,
+                "subject": subject,
+                "body": body,
+            })
+        })
+        .collect();
+    sqlx::query(
+        "INSERT INTO notification_templates \
+            (id, code, channel, lang, subject_template, body_template, confidentiality_class, \
+             version, active) \
+         SELECT r.id, r.code, r.channel::\"NotificationChannel\", r.lang::\"NotificationLang\", \
+                r.subject, r.body, 'MERCHANT'::\"ConfidentialityClass\", 1, true \
+           FROM jsonb_to_recordset($1::jsonb) AS r( \
+                id uuid, code text, channel text, lang text, subject text, body text) \
+         ON CONFLICT (code, channel, lang, version) DO NOTHING",
+    )
+    .bind(Value::Array(rows))
+    .execute(&mut *connection)
+    .await
+    .map_err(database_error)?;
+    Ok(())
+}
+
 /// `queueKybNotification`: ensure the templates, then queue one row per channel (the unique event id
 /// makes the queue idempotent across retried ticks).
 async fn queue_kyb_notification(
@@ -3036,25 +3071,9 @@
     payload: Value,
     event_key: &str,
 ) -> Result<(), ApiError> {
-    for (template_code, channel, lang, subject, body) in KYB_TEMPLATES {
-        sqlx::query(
-            "INSERT INTO notification_templates \
-                (id, code, channel, lang, subject_template, body_template, confidentiality_class, \
-                 version, active) \
-             VALUES ($1, $2, $3::\"NotificationChannel\", $4::\"NotificationLang\", $5, $6, \
-                     'MERCHANT'::\"ConfidentialityClass\", 1, true) \
-             ON CONFLICT (code, channel, lang, version) DO NOTHING",
-        )
-        .bind(pg_types::new_v7())
-        .bind(template_code)
-        .bind(channel)
-        .bind(lang)
-        .bind(subject)
-        .bind(body)
-        .execute(&state.pools.main)
-        .await
-        .map_err(database_error)?;
-    }
+    let mut connection = state.pools.main.acquire().await.map_err(database_error)?;
+    ensure_kyb_templates(&mut connection).await?;
+    drop(connection);
     let merchant = sqlx::query("SELECT contact_email, contact_phone FROM merchants WHERE id = $1")
         .bind(merchant_id)
         .fetch_optional(&state.pools.main)
```

## 14. Batch admin lifecycle and KYB templates

Source `32690e5d`. `ensure_templates` serving `queue_merchant_lifecycle_notification` and `queue_kyb_notification`: `cargo test -p core-rs admin_writes`. Expect 6 lifecycle and 20 KYB rows on separate fresh runs. Preserve early returns. On an empty isolated template table, seed twice, compare code/channel/language, subject (including NULL), body, confidentiality, active and version, verify a preexisting edited row is unchanged, and check rollback/retry on a caller transaction where available.

```diff
--- a/backend-rs/bins/core-rs/src/routes/admin_writes/merchants.rs
+++ b/backend-rs/bins/core-rs/src/routes/admin_writes/merchants.rs
@@ -4419,30 +4419,37 @@
     Ok(())
 }

-async fn ensure_template(
+async fn ensure_templates(
     connection: &mut PgConnection,
-    code: &str,
-    channel: &str,
-    lang: &str,
-    subject: Option<&str>,
-    body: &str,
+    rows: &[(&str, &str, &str, Option<&str>, &str)],
 ) -> Result<(), ApiError> {
-    let id = pg_types::new_v7();
+    // One statement for every row (an insert per row before): the rows travel as JSON through
+    // `jsonb_to_recordset` and the conflict clause is unchanged.
     let now = now_ms().naive_utc();
+    let payload: Vec<Value> = rows
+        .iter()
+        .map(|(code, channel, lang, subject, body)| {
+            json!({
+                "id": pg_types::new_v7().to_string(),
+                "code": code,
+                "channel": channel,
+                "lang": lang,
+                "subject": subject,
+                "body": body,
+            })
+        })
+        .collect();
     sqlx::query(
         "INSERT INTO notification_templates (id, created_at, updated_at, code, channel, lang, \
           subject_template, body_template, confidentiality_class, version, active) \
-         VALUES ($1::uuid, $2, $2, $3, $4::\"NotificationChannel\", $5::\"NotificationLang\", $6, \
-                 $7, 'MERCHANT', 1, TRUE) \
+         SELECT r.id, $2, $2, r.code, r.channel::\"NotificationChannel\", \
+                r.lang::\"NotificationLang\", r.subject, r.body, 'MERCHANT', 1, TRUE \
+           FROM jsonb_to_recordset($1::jsonb) AS r( \
+                id uuid, code text, channel text, lang text, subject text, body text) \
          ON CONFLICT (code, channel, lang, version) DO NOTHING",
     )
-    .bind(id)
+    .bind(Value::Array(payload))
     .bind(now)
-    .bind(code)
-    .bind(channel)
-    .bind(lang)
-    .bind(subject)
-    .bind(body)
     .execute(&mut *connection)
     .await
     .map_err(crate::routes::common::database_error)?;
@@ -4481,23 +4488,20 @@
     let Ok(mut connection) = pool.acquire().await else {
         return;
     };
-    for (template, subject, body) in TEMPLATES {
-        if ensure_template(&mut connection, template, "IN_APP", "EN", None, body)
-            .await
-            .is_err()
-            || ensure_template(
-                &mut connection,
-                template,
-                "EMAIL",
-                "EN",
-                Some(subject),
-                body,
-            )
-            .await
-            .is_err()
-        {
-            return;
-        }
+    let lifecycle_rows: Vec<(&str, &str, &str, Option<&str>, &str)> = TEMPLATES
+        .iter()
+        .flat_map(|(template, subject, body)| {
+            [
+                (*template, "IN_APP", "EN", None, *body),
+                (*template, "EMAIL", "EN", Some(*subject), *body),
+            ]
+        })
+        .collect();
+    if ensure_templates(&mut connection, &lifecycle_rows)
+        .await
+        .is_err()
+    {
+        return;
     }
     for channel in ["IN_APP", "EMAIL"] {
         let ciphertext = if channel == "EMAIL" {
@@ -4692,13 +4696,11 @@
     let Ok(mut connection) = pool.acquire().await else {
         return;
     };
-    for (template_code, channel, lang, subject, body) in KYB_TEMPLATES {
-        if ensure_template(&mut connection, template_code, channel, lang, subject, body)
-            .await
-            .is_err()
-        {
-            return;
-        }
+    if ensure_templates(&mut connection, &KYB_TEMPLATES)
+        .await
+        .is_err()
+    {
+        return;
     }
     for channel in ["IN_APP", "EMAIL"] {
         let ciphertext = if channel == "EMAIL" {
```

## 15. Batch governance lifecycle templates

Source `32690e5d`. `queue_merchant_lifecycle_notification` and private seed helper: `cargo test -p pg-gov-exec`. Expect three codes × two channels, EN only. On an empty isolated template table, seed twice, compare code/channel/language, subject (including NULL), body, confidentiality, active and version, verify a preexisting edited row is unchanged, and check rollback/retry on a caller transaction where available.

```diff
--- a/backend-rs/crates/pg-gov-exec/src/support.rs
+++ b/backend-rs/crates/pg-gov-exec/src/support.rs
@@ -660,6 +660,44 @@
     Ok(())
 }

+/// Ensure the three lifecycle templates (in-app and e-mail, English) in one statement.
+async fn ensure_lifecycle_templates(
+    connection: &mut PgConnection,
+    now: DateTime<Utc>,
+) -> Result<(), GovExecError> {
+    // Every lifecycle template row travels as JSON through one `jsonb_to_recordset` insert (a
+    // statement per row before); the conflict clause is unchanged.
+    let rows: Vec<Value> = LIFECYCLE_TEMPLATES
+        .iter()
+        .flat_map(|(code, subject, body)| {
+            ["IN_APP", "EMAIL"].map(move |channel| {
+                serde_json::json!({
+                    "id": pg_types::new_v7().to_string(),
+                    "code": code,
+                    "channel": channel,
+                    "subject": if channel == "EMAIL" { Some(*subject) } else { None },
+                    "body": body,
+                })
+            })
+        })
+        .collect();
+    sqlx::query(
+        "INSERT INTO notification_templates (id, created_at, updated_at, code, channel, lang,
+                                             subject_template, body_template,
+                                             confidentiality_class, version, active)
+         SELECT r.id, $2, $2, r.code, r.channel::\"NotificationChannel\", 'EN', r.subject, r.body,
+                'MERCHANT'::\"ConfidentialityClass\", 1, true
+           FROM jsonb_to_recordset($1::jsonb) AS r(
+                id uuid, code text, channel text, subject text, body text)
+         ON CONFLICT (code, channel, lang, version) DO NOTHING",
+    )
+    .bind(Value::Array(rows))
+    .bind(now.naive_utc())
+    .execute(&mut *connection)
+    .await?;
+    Ok(())
+}
+
 /// `queueMerchantLifecycleNotification` (`lib/merchantOps.ts:218-280`).
 pub async fn queue_merchant_lifecycle_notification(
     connection: &mut PgConnection,
@@ -709,31 +747,7 @@
         .filter(|value| is_real_email(value))
         .or_else(|| merchant_email.clone().filter(|value| is_real_email(value)));

-    for (template_code, subject, body) in LIFECYCLE_TEMPLATES {
-        for channel in ["IN_APP", "EMAIL"] {
-            sqlx::query(
-                "INSERT INTO notification_templates (id, created_at, updated_at, code, channel, lang,
-                                                     subject_template, body_template,
-                                                     confidentiality_class, version, active)
-                 VALUES ($1::uuid, $2, $3, $4, $5::\"NotificationChannel\", 'EN', $6, $7,
-                         'MERCHANT', 1, true)
-                 ON CONFLICT (code, channel, lang, version) DO NOTHING",
-            )
-            .bind(pg_types::new_v7())
-            .bind(now.naive_utc())
-            .bind(now.naive_utc())
-            .bind(template_code)
-            .bind(channel)
-            .bind(if channel == "EMAIL" {
-                Some(*subject)
-            } else {
-                None
-            })
-            .bind(*body)
-            .execute(&mut *connection)
-            .await?;
-        }
-    }
+    ensure_lifecycle_templates(connection, now).await?;

     for (template_code, _subject, _body) in LIFECYCLE_TEMPLATES {
         for channel in ["IN_APP", "EMAIL"] {
```

## 16. Batch worker template definitions

Source `32690e5d`. `ensure_notice_templates`: `cargo test -p pg-workers`. Include zero definitions, duplicate definitions and multiple audiences; retry immediately after rollback. No global memo. On an empty isolated template table, seed twice, compare code/channel/language, subject (including NULL), body, confidentiality, active and version, verify a preexisting edited row is unchanged, and check rollback/retry on a caller transaction where available.

```diff
--- a/backend-rs/crates/pg-workers/src/notices.rs
+++ b/backend-rs/crates/pg-workers/src/notices.rs
@@ -239,28 +239,50 @@
     conn: &mut PgConnection,
     definitions: &[&NoticeDefinition],
 ) -> Result<(), WorkerError> {
-    for definition in definitions {
-        for template in &definition.templates {
-            sqlx::query(
-                "INSERT INTO notification_templates (
-                    id, created_at, updated_at, code, channel, lang, subject_template, body_template,
-                    confidentiality_class, version, active
-                 ) VALUES ($1, now(), now(), $2, $3::\"NotificationChannel\",
-                           $4::\"NotificationLang\", $5, $6, $7::\"ConfidentialityClass\", 1, true)
-                 ON CONFLICT (code, channel, lang, version) DO NOTHING",
-            )
-            .bind(Uuid::now_v7())
-            .bind(definition.code)
-            .bind(template.channel.as_str())
-            .bind(template.lang.as_str())
-            .bind(template.subject)
-            .bind(template.body)
-            .bind(confidentiality_str(definition.audience))
-            .execute(&mut *conn)
-            .await
-            .map_err(notice_error)?;
-        }
-    }
+    // One statement for every template of every definition (an insert per row before); the rows
+    // travel as JSON through `jsonb_to_recordset` and the conflict clause is unchanged.
+    let rows: Vec<Value> = definitions
+        .iter()
+        .flat_map(|definition| {
+            definition.templates.iter().map(move |template| {
+                (
+                    definition.code,
+                    template,
+                    confidentiality_str(definition.audience),
+                )
+            })
+        })
+        .map(|(code, template, class)| {
+            serde_json::json!({
+                "id": Uuid::now_v7().to_string(),
+                "code": code,
+                "channel": template.channel.as_str(),
+                "lang": template.lang.as_str(),
+                "subject": template.subject,
+                "body": template.body,
+                "class": class,
+            })
+        })
+        .collect();
+    if rows.is_empty() {
+        return Ok(());
+    }
+    sqlx::query(
+        "INSERT INTO notification_templates (
+            id, created_at, updated_at, code, channel, lang, subject_template, body_template,
+            confidentiality_class, version, active
+         )
+         SELECT r.id, now(), now(), r.code, r.channel::\"NotificationChannel\",
+                r.lang::\"NotificationLang\", r.subject, r.body,
+                r.class::\"ConfidentialityClass\", 1, true
+           FROM jsonb_to_recordset($1::jsonb) AS r(
+                id uuid, code text, channel text, lang text, subject text, body text, class text)
+         ON CONFLICT (code, channel, lang, version) DO NOTHING",
+    )
+    .bind(Value::Array(rows))
+    .execute(&mut *conn)
+    .await
+    .map_err(notice_error)?;
     Ok(())
 }

```

## 17. Read compliance merchant and admin together

Source `32690e5d`. `queue_prefixed_merchant_notice` and `load_merchant_with_admin`: `cargo test -p pg-workers compliance`. Check missing merchant, inactive-only admins, earliest active admin, fallback contact, absent cipher, same event replay. Keep per-channel writes and caller connection.

```diff
--- a/backend-rs/crates/pg-workers/src/compliance_workers/notify.rs
+++ b/backend-rs/crates/pg-workers/src/compliance_workers/notify.rs
@@ -143,40 +143,44 @@
     contact_phone: Option<String>,
 }

-async fn load_merchant(
+/// The merchant and its active `MERCHANT_ADMIN` in one statement (a read each before).
+async fn load_merchant_with_admin(
     conn: &mut PgConnection,
     id: Uuid,
-) -> Result<Option<MerchantContact>, WorkerError> {
-    let row = sqlx::query("SELECT id, contact_email, contact_phone FROM merchants WHERE id = $1")
-        .bind(id)
-        .fetch_optional(&mut *conn)
-        .await
-        .map_err(|error| WorkerError::Failed(format!("notice merchant: {error}")))?;
-    Ok(row.map(|row| MerchantContact {
-        id: row.get("id"),
-        contact_email: row.get("contact_email"),
-        contact_phone: row.get("contact_phone"),
-    }))
-}
-
-async fn load_merchant_admin(
-    conn: &mut PgConnection,
-    merchant_id: Uuid,
-) -> Result<Option<UserContact>, WorkerError> {
+) -> Result<Option<(MerchantContact, Option<UserContact>)>, WorkerError> {
     let row = sqlx::query(
-        "SELECT id, email, phone FROM users
-          WHERE merchant_id = $1 AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE'
-          ORDER BY created_at ASC LIMIT 1",
-    )
-    .bind(merchant_id)
+        "SELECT m.id AS merchant_id, m.contact_email, m.contact_phone,
+                u.id AS user_id, u.email AS user_email, u.phone AS user_phone
+           FROM merchants m
+           LEFT JOIN LATERAL (
+                SELECT id, email, phone FROM users
+                 WHERE merchant_id = m.id AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE'
+                 ORDER BY created_at ASC LIMIT 1
+           ) u ON TRUE
+          WHERE m.id = $1",
+    )
+    .bind(id)
     .fetch_optional(&mut *conn)
     .await
-    .map_err(|error| WorkerError::Failed(format!("notice merchant admin: {error}")))?;
-    Ok(row.map(|row| UserContact {
-        id: row.get("id"),
-        email: row.get("email"),
-        phone: row.get("phone"),
-    }))
+    .map_err(|error| WorkerError::Failed(format!("notice merchant: {error}")))?;
+    let decode = |error: sqlx::Error| WorkerError::Failed(format!("notice merchant: {error}"));
+    let Some(row) = row else {
+        return Ok(None);
+    };
+    let merchant = MerchantContact {
+        id: row.try_get("merchant_id").map_err(decode)?,
+        contact_email: row.try_get("contact_email").map_err(decode)?,
+        contact_phone: row.try_get("contact_phone").map_err(decode)?,
+    };
+    let recipient = match row.try_get::<Option<Uuid>, _>("user_id").map_err(decode)? {
+        Some(id) => Some(UserContact {
+            id,
+            email: row.try_get("user_email").map_err(decode)?,
+            phone: row.try_get("user_phone").map_err(decode)?,
+        }),
+        None => None,
+    };
+    Ok(Some((merchant, recipient)))
 }

 /// Queues one merchant notice with the family prefix in the unique event id.
@@ -194,10 +198,9 @@
     cipher: Option<&dyn NoticeAddressCipher>,
 ) -> Result<u32, WorkerError> {
     ensure_notice_templates(conn, &[definition]).await?;
-    let Some(merchant) = load_merchant(conn, merchant_id).await? else {
+    let Some((merchant, recipient)) = load_merchant_with_admin(conn, merchant_id).await? else {
         return Ok(0);
     };
-    let recipient = load_merchant_admin(conn, merchant.id).await?;
     let email = recipient
         .as_ref()
         .and_then(|user| user.email.as_deref())
```

## 18. Count benchmark completions exactly once

Source `883f175d`. `run_stage`: `cargo test -p pg-bench`. Use a delayed fixture longer than the stage, one closed-loop worker: one cutoff, no drop, no success/failure. At one open-loop request per 10 seconds with a 1-second stage expect one initial request, one drop, no cutoff, and return near 1s. With fast responses ensure latencies count only completions. Retain existing timestamps. A client timeout cannot undo a server write; reset fixtures between runs.

```diff
--- a/backend-rs/bins/pg-bench/src/load.rs
+++ b/backend-rs/bins/pg-bench/src/load.rs
@@ -323,6 +323,7 @@
     let stats = Arc::new(Stats::default());
     let semaphore = Arc::new(Semaphore::new(settings.max_concurrency.max(1)));
     let deadline = Instant::now() + duration;
+    let deadline_timer = tokio::time::Instant::from_std(deadline);
     let stage_started = epoch_seconds();
     let mut tasks = Vec::new();

@@ -340,24 +341,36 @@
             tasks.push(tokio::spawn(async move {
                 while Instant::now() < deadline {
                     let started = Instant::now();
-                    let outcome = execute_one(&context, scenario, timeout).await;
-                    let elapsed = started.elapsed();
-                    if record {
-                        stats.record(&outcome, elapsed);
+                    match tokio::time::timeout_at(
+                        deadline_timer,
+                        execute_one(&context, scenario, timeout),
+                    )
+                    .await
+                    {
+                        Ok(outcome) if Instant::now() < deadline => {
+                            if record {
+                                stats.record(&outcome, started.elapsed());
+                            }
+                        }
+                        _ => {
+                            stats.cutoff.fetch_add(1, Ordering::Relaxed);
+                            break;
+                        }
                     }
                 }
             }));
         }
-        // The open-loop branch spends the stage window spawning at the target rate; the
-        // closed-loop branch must let its workers run until the same deadline before aborting the
-        // one request each worker still has in flight.
-        tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
+        tokio::time::sleep_until(deadline_timer).await;
     } else {
         let interval = Duration::from_secs_f64(1.0 / rate);
         let mut ticker = tokio::time::interval(interval);
         ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
         loop {
-            ticker.tick().await;
+            tokio::select! {
+                biased;
+                () = tokio::time::sleep_until(deadline_timer) => break,
+                _ = ticker.tick() => {}
+            }
             if Instant::now() >= deadline {
                 break;
             }
@@ -374,10 +387,25 @@
             stats.max_inflight.fetch_max(current, Ordering::Relaxed);
             tasks.push(tokio::spawn(async move {
                 let started = Instant::now();
-                let outcome = execute_one(&context, scenario, timeout).await;
-                let elapsed = started.elapsed();
-                if record {
-                    stats.record(&outcome, elapsed);
+                if started >= deadline {
+                    stats.dropped.fetch_add(1, Ordering::Relaxed);
+                    stats.inflight.fetch_sub(1, Ordering::Relaxed);
+                    return;
+                }
+                match tokio::time::timeout_at(
+                    deadline_timer,
+                    execute_one(&context, scenario, timeout),
+                )
+                .await
+                {
+                    Ok(outcome) if Instant::now() < deadline => {
+                        if record {
+                            stats.record(&outcome, started.elapsed());
+                        }
+                    }
+                    _ => {
+                        stats.dropped.fetch_add(1, Ordering::Relaxed);
+                    }
                 }
                 stats.inflight.fetch_sub(1, Ordering::Relaxed);
                 drop(permit);
@@ -385,26 +413,10 @@
         }
     }

-    // The stage window is exactly `duration`. A request still running at the deadline was not
-    // completed inside the window; abort it and count it as dropped. Waiting for stragglers would
-    // inflate `achieved` with work completed outside the measured interval, which makes an
-    // overloaded stage look faster than the host can actually sustain.
-    let mut aborted = 0_u64;
-    for task in &tasks {
-        if !task.is_finished() {
-            task.abort();
-            aborted += 1;
-        }
-    }
-    if settings.closed_loop {
-        // Closed-loop workers always have one request in flight at the deadline; this is the
-        // measurement cutoff, not an admission drop.
-        stats.cutoff.fetch_add(aborted, Ordering::Relaxed);
-    } else {
-        stats.dropped.fetch_add(aborted, Ordering::Relaxed);
-    }
+    // Each task owns its deadline accounting, so a completion cannot also be
+    // counted as a cutoff. Await only the completion/cancellation bookkeeping.
     for task in tasks {
-        let _ = task.await;
+        task.await.context("benchmark request task failed")?;
     }
     let mut result = stats.finish(rate, duration);
     result.closed_loop = settings.closed_loop;
```

## 19. Fix fallback process attribution

Source `883f175d`. `SAMPLER_SCRIPT`, `proc_attribution_handles_truncation_fallback_and_pid_reuse`: `cargo test -p pg-bench sampler`. Verify cgroup results unchanged; with no cgroups check truncated names, argv fallback, PID reuse and PSS over RSS. Fallback measures differences for processes seen in consecutive samples, not CPU before first sighting or after disappearance.

```diff
--- a/backend-rs/bins/pg-bench/src/sampler.rs
+++ b/backend-rs/bins/pg-bench/src/sampler.rs
@@ -210,6 +210,62 @@
   fi
 done
 CLK_TCK=$(getconf CLK_TCK 2>/dev/null || echo 100)
+declare -A previous_ticks=() total_ticks=()
+
+service_name() {
+  case "$1" in
+    core-rs|pg-core-back|pg-core-sandbox) key="pg-core-back" ;;
+    admin-edge|pg-admin-edge|pg-admin-back) key="pg-admin-edge" ;;
+    merchant-edge|pg-merchant-edge|pg-merchant-bac|pg-merchant-back) key="pg-merchant-edge" ;;
+    checkout-edge|pg-checkout-edg|pg-checkout-edge|pg-checkout-bac|pg-checkout-back) key="pg-checkout-edge" ;;
+    fake-rails-rs|pg-fake-rails-b|pg-fake-rails-back) key="fake-rails-rs" ;;
+    postgres|postmaster) key="postgres" ;;
+    redis-server|valkey-server) key="redis" ;;
+    pgbouncer) key="pgbouncer" ;;
+    backup-daemon-r|backup-daemon-rs) key="pg-backup-daemon" ;;
+    object-storage-|object-storage-daemon-rs) key="pg-object-storage" ;;
+    *) return 1 ;;
+  esac
+}
+
+sample_services() {
+  local proc_dir=$1 pid_dir stat_line fields comm key argv ticks mem_b identity prior
+  local -a stat_fields
+  local -A current_ticks=() memory=()
+  for pid_dir in "$proc_dir"/[0-9]*; do
+    IFS= read -r stat_line 2>/dev/null < "$pid_dir/stat" || continue
+    fields=${stat_line##*) }
+    comm=${stat_line%" $fields"}
+    comm=${comm#*(}
+    comm=${comm%)}
+    if ! service_name "$comm"; then
+      IFS= read -r -d '' argv 2>/dev/null < "$pid_dir/cmdline" || continue
+      service_name "${argv##*/}" || continue
+    fi
+    # Fields below start at stat field 3 (state); identity includes starttime
+    # so a recycled PID cannot contribute another process's CPU time.
+    read -r -a stat_fields <<< "$fields"
+    [ "${#stat_fields[@]}" -ge 22 ] || continue
+    identity="${pid_dir##*/}:${stat_fields[19]}:$key"
+    ticks=$((stat_fields[11] + stat_fields[12]))
+    mem_b=$(awk '/^Pss:/ {print $2 * 1024; found=1; exit} /^Rss:/ && !found {rss=$2 * 1024} END {if (!found) print rss + 0}' "$pid_dir/smaps_rollup" 2>/dev/null || echo 0)
+    prior=${previous_ticks[$identity]:-$ticks}
+    current_ticks[$identity]=$ticks
+    total_ticks[$key]=$(( ${total_ticks[$key]:-0} + (ticks >= prior ? ticks - prior : 0) ))
+    memory[$key]=$(( ${memory[$key]:-0} + ${mem_b:-0} ))
+  done
+  previous_ticks=()
+  for identity in "${!current_ticks[@]}"; do
+    previous_ticks[$identity]=${current_ticks[$identity]}
+  done
+  svc="{"
+  for key in "${!total_ticks[@]}"; do
+    svc="$svc\"$key\":{\"cpu_usec\":$((total_ticks[$key] * 1000000 / CLK_TCK)),\"mem_bytes\":${memory[$key]:-0}},"
+  done
+  svc="${svc%,}}"
+  if [ "$svc" = "{" ]; then svc="{}"; fi
+}
+
 while true; do
   ts=$(date +%s)
   read -r _ c_user c_nice c_system c_idle c_iowait c_irq c_softirq c_steal _ < /proc/stat
@@ -228,36 +284,11 @@
       mem_bytes=$(cat "/sys/fs/cgroup$cg/memory.current" 2>/dev/null || true)
       svc="$svc\"$u\":{\"cpu_usec\":${cpu_usec:-0},\"mem_bytes\":${mem_bytes:-0}},"
     done
+    svc="${svc%,}}"
+    if [ "$svc" = "{" ]; then svc="{}"; fi
   else
-    declare -A PROC_CPU=()
-    declare -A PROC_MEM=()
-    for pid_dir in /proc/[0-9]*; do
-      pid=${pid_dir#/proc/}
-      comm=$(cat "$pid_dir/comm" 2>/dev/null || true)
-      case "$comm" in
-        core-rs|pg-core-back) key="pg-core-back" ;;
-        admin-edge|pg-admin-edge) key="pg-admin-edge" ;;
-        merchant-edge|pg-merchant-edge) key="pg-merchant-edge" ;;
-        checkout-edge|pg-checkout-edge) key="pg-checkout-edge" ;;
-        fake-rails-rs) key="fake-rails-rs" ;;
-        postgres) key="postgres" ;;
-        redis-server|valkey-server) key="redis" ;;
-        pgbouncer) key="pgbouncer" ;;
-        *) continue ;;
-      esac
-      ticks=$(awk -F') ' 'NF>=2 {split($2, a, " "); print a[12] + a[13]}' "$pid_dir/stat" 2>/dev/null || echo 0)
-      mem_b=$(awk '/^Pss:/ {print $2 * 1024; found=1; exit} /^Rss:/ && !found {rss=$2 * 1024} END {if (!found) print rss + 0}' "$pid_dir/smaps_rollup" 2>/dev/null || echo 0)
-      cpu_us=$(( ${ticks:-0} * 1000000 / CLK_TCK ))
-      PROC_CPU[$key]=$(( ${PROC_CPU[$key]:-0} + cpu_us ))
-      PROC_MEM[$key]=$(( ${PROC_MEM[$key]:-0} + ${mem_b:-0} ))
-    done
-    for key in "${!PROC_CPU[@]}"; do
-      svc="$svc\"$key\":{\"cpu_usec\":${PROC_CPU[$key]},\"mem_bytes\":${PROC_MEM[$key]}},"
-    done
-    unset PROC_CPU PROC_MEM
+    sample_services /proc
   fi
-  svc="${svc%,}}"
-  if [ "$svc" = "{" ]; then svc="{}"; fi
   if [ -n "${DATABASE_URL:-}" ]; then
     pg=$(psql "$DATABASE_URL" -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
   elif sudo -n -u postgres true 2>/dev/null; then
@@ -326,6 +357,45 @@
     use super::*;

     #[test]
+    fn proc_attribution_handles_truncation_fallback_and_pid_reuse() {
+        let setup = SAMPLER_SCRIPT.split_once("\nwhile true; do").unwrap().0;
+        let output = std::process::Command::new("bash")
+            .arg("-c")
+            .arg(format!(
+                r#"{setup}
+proc_dir=$(mktemp -d)
+trap 'rm -rf -- "$proc_dir"' EXIT
+mkdir "$proc_dir"/{{1,2,3}}
+CLK_TCK=100
+printf 'Rss: 16 kB\nPss: 8 kB\n' > "$proc_dir/2/smaps_rollup"
+process() {{
+  printf '%s (%s) S 0 0 0 0 0 0 0 0 0 0 %s 0 0 0 0 0 0 0 %s 0 2\n' \
+    "$1" "$2" "$3" "$4" > "$proc_dir/$1/stat"
+}}
+process 1 pg-checkout-bac 20 1
+process 2 'custom ) name' 30 2
+printf '/opt/bin/fake-rails-rs\0other_arg\0' > "$proc_dir/2/cmdline"
+process 3 postgres 40 3
+sample_services "$proc_dir"
+process 1 pg-checkout-bac 25 1
+process 2 'custom ) name' 32 2
+process 3 postgres 500 4
+sample_services "$proc_dir"
+printf '%s\n' "$svc"
+"#
+            ))
+            .output()
+            .expect("bash sampler fixture");
+        assert!(output.status.success(), "{:?}", output);
+        let sample: BTreeMap<String, ServiceSample> =
+            serde_json::from_slice(&output.stdout).expect("service samples");
+        assert_eq!(sample["pg-checkout-edge"].cpu_usec, 50_000);
+        assert_eq!(sample["fake-rails-rs"].cpu_usec, 20_000);
+        assert_eq!(sample["fake-rails-rs"].mem_bytes, 8192);
+        assert_eq!(sample["postgres"].cpu_usec, 0);
+    }
+
+    #[test]
     fn a_sampler_line_parses_the_cpu_and_service_fields() {
         let sample = parse_sample(
             "1\t0.25\t123\t456\t1000\t700\t50\t2048\t2\t10\t20\t\
```
