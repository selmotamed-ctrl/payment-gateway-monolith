# Reviews and evidence

Planner-owned review artifacts live here.

- `adversarial-01.md`, `adversarial-02.md` — fresh adversarial review rounds and their resolutions.\n- `baseline-gates.txt` — real output of `bash design/16-uat-redesign/1214/gates/run-all.sh` against the repository before implementation (2026-12-22). All 7 gates fail for expected reasons and Gate 3 makes no mutations.
- `approval.json` — to be written at Gate B with the approved plan commit hash and SHA-256 manifest of the frozen planner files; absent until the user approves.
- `RC-1/` … `RC-4/` — coding agent evidence for the review checkpoints after WP-02, WP-04, WP-05 and WP-07, plus reviewer PASS rows.
- `WP-01/` … `WP-11/` — raw command output, test counts, screenshots, proof JSON and network evidence for each package.
- `cold-reader/` — per-station `S-xx-...-answers.md`, `S-xx-...-reader-session.txt` attestation, desktop/mobile screenshots and `manifest.json` (`authorId: deepseek-v4.1-flash-1214`, `implementerId`, `stations[]`) validated by `gate-05`.
- `final/` — final live run proofs, coverage snapshot, export Markdown/JSON, settings verify rows, gate output, screencast/screenshot set, `coverage-audit.md`, `parity-search.md`, `secret-scan.txt`, `verdict.md` and any `next-work.md`.

Rules: no secrets in any artifact (redact by path/line reference if found); no fabricated/simulated outputs; reviewer reruns gates independently and writes its own verdict.
