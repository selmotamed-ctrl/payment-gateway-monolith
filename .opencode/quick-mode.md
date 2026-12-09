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
- `cargo clippy`, full typechecks, lint gates, UI audit and icon gates;
- benchmarks, stress runs and benchmark reports;
- `project-design` regeneration, parts edits and `TRACKER.md` entries, unless the user asks;
- full release verification beyond what the deploy engine already performs.

### What QUICK CHANGE still does

- read the relevant code and make the requested change;
- keep the non-negotiable invariants (money precision, maker-checker, authorities, atomic ledger/outbox/audit, no secrets in logs, English/Arabic text for new UI strings);
- run only the smallest command needed to make the change compile or the deploy succeed (for example one `cargo check` for the touched crate, or the portal build the deploy needs);
- commit the change;
- deploy to the requested environment and report the deploy result plus one health check;
- list the checks that were deferred so they can be run later in the full batch.

FULL mode resumes when the user says "full mode", "do the full checks", or runs `/full`; a new session without one of the QUICK triggers is also FULL.

