# Round 6 — Adversarial Diff Review

One read-only reviewer attacked the R6 diff (velocity batch, flow `Arc`, template borrows, AML
`Arc`, search flag) before the measurement build.

## Blocking findings (fixed before the build)

### [R6-ADV-01] P0 — `rule_index` decoded as i64 but selected as int4
- The `UNION ALL` batch pushed the branch index as a bare integer literal
  (`position.to_string()` → `INT4`), while the row was read with
  `try_get::<i64, _>("rule_index")`. sqlx 0.9 enforces exact type compatibility, so **every initiate
  with an effective velocity rule** would fail the guard with `500 SERVER_ERROR` (the counter store
  is not wired in production, so the SQL path is always used).
- **Fix:** select `...::bigint AS rule_index`; the decode stays `i64`. Verified by compiling and by
  the guard/velocity tests + W1 (which exercises the seeded velocity rules).

### [R6-ADV-02] P1 — `scoped_window` became dead code after the batch
- Moving every rule to the batch left `scoped_window` unreferenced; `cargo clippy -- -D warnings`
  would fail the CI gate.
- **Fix:** a single pending rule keeps the original single-query path (`scoped_window`), and only
  two or more rules use the `UNION ALL` batch. This also avoids a pointless UNION for one rule.

## Confirmed sound

- Bind order matches SQL push order in every branch; the status predicate is bind-free static SQL;
  each branch is a standalone aggregate; `None` IP/phone/card scopes omit the predicate exactly as
  before; empty `pending` skips the query; Decimal/`SUM` expression and `parse_money_column` are
  unchanged; pending order maps back to rule order.
- `window_stats: Arc<AmlWindowStats>` matches the producer and all readers; only the test mutates
  via `Arc::make_mut`; no owned consumer.
- `get_steps_arc` lifetimes are valid at all four sites; values are identical (the provider already
  returned an Arc) and only a deep clone is removed; `MaterializedGatewayFlow`/test fakes fall back
  to the default impl.
- `select_from_roots` reproduces `select` over `Value::Object(roots)` (first-segment map lookup,
  object/numeric-array traversal, missing → None) and keeps the direct-root fallback; normalized
  paths are never empty, so no panic.
- The search flag is read before the provider loop on every path, including explicit types, and
  `plane` is fully removed. Residual P3: the `AtomicBool` is process-global, so a concurrent
  request or toggle can flip it mid-loop (request-start snapshot instead of the old per-provider
  refresh; failure mode unchanged).

**Verdict: the two findings were fixed before the build; no open P0/P1.**
