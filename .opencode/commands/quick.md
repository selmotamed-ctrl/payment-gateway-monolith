---
description: Enter QUICK CHANGE mode (clean code, bare-minimum tests, fast/regular deploy choice)
agent: quick
---

Enter **QUICK CHANGE** mode for: $ARGUMENTS

Follow `.opencode/quick-mode.md` and the `Operating modes` section of `AGENTS.md`.

1. Write clean, invariant-compliant code and clean, focused tests — quick does not mean sloppy.
2. Complete all code and test edits before running any command; never interleave builds or tests with editing.
3. Run only the bare-minimum compile check and targeted test(s) for the touched crate/file at the end.
4. Do not commit or deploy unless explicitly instructed in `$ARGUMENTS`. If deployment is requested without specifying `fast` or `regular`, ask the user whether to run **fast deploy** (`--fast`, non-production only) or **regular deploy** before executing.
5. Append a concise entry to `.opencode/quick-changes.md` so a later `/full` sweep handles all deferred gates and `project-design/` + `TRACKER.md` updates.
