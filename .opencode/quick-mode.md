## Operating modes: FULL vs QUICK CHANGE

OpenCode has two working modes for this repository. The default is **FULL**.

**QUICK CHANGE** is active when any of these is true:

- the user says "quick change", "quick mode", "fast mode", or similar;
- the user runs the `/quick` command;
- the **Quick Change** agent is selected in the OpenCode TUI.

When QUICK CHANGE is active, every assistant response starts with:

```text
Mode: QUICK CHANGE
```

### What QUICK CHANGE skips

- broad unit/integration/e2e suites, `cargo test --workspace`, Vitest/Playwright runs;
- `cargo clippy`, full workspace typechecks, lint gates, UI audit and icon gates;
- benchmarks, stress runs and benchmark reports;
- `project-design` regeneration, `project-design/parts/**` edits and `project-design/TRACKER.md` entries, unless the user asks;
- committing (`git commit`) and deploying (`deploy.sh` / `pgctl`), unless the user explicitly instructs it.

### What QUICK CHANGE still does

- read only the relevant code and make a focused, safe, production-grade change (no shortcuts that weaken security, validation, error handling, or data integrity);
- keep all non-negotiable invariants and `@pg/ui` rules in `AGENTS.md` (PostgreSQL 18 only, `Decimal`/`rust_decimal`/`NUMERIC(18,4)` money, server-side maker-checker, `core-rs` authority enforcement, edge isolation, atomic ledger/outbox/audit writes, no secrets/ciphertext/AML-confidential data in logs, English/Arabic text for new UI strings, shared XLSX pipeline, no forbidden raw HTML controls);
- **finish every write first, then verify once at the end.** Complete all code edits, documentation changes and new test files (written, not run) before executing anything. Do not interleave per-file or per-edit compiles, typechecks, builds or test runs; if a compile/build check is justified, run the single smallest one for the touched crate/package only after implementation is finished. Tests written during a quick change are handed to the later `/full` sweep, never executed here;
- document the change as quick by appending a concise one-line entry to `.opencode/quick-changes.md` (date, summary, files, end-of-implementation build check run, deferred checks/tests/docs) so the next `/full` sweep covers further tests and checks;
- **do not commit or deploy unless explicitly instructed** — if the user instructs a commit and/or deploy, carry it out (and report the deploy result plus one health check);
- end concisely with what changed, the end-of-implementation compile/build check result, and the deferred checks for the later `/full` batch.

FULL mode resumes when the user says "full mode", "do the full checks", or runs `/full`; a new session without one of the QUICK triggers is also FULL.

