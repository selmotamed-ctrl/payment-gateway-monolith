# Round 0 — Adversarial Diff Review

**Not applicable: Round 0 changes no product code.** The working tree at the baseline commit
(`5202fa15`) was used unmodified; the only files written are benchmark/report artifacts.

The mandatory Phase-3.5 adversarial diff review starts at Round 1. Round 0's adversarial surface is
the W8 suite itself (double-spend, duplicate idempotency, single-use link, cross-tenant), whose
results are recorded in `w8-adversarial.txt`; the single-use race exposed one real P0 (36 HTTP 500
from the `(link_id, idempotency_key)` unique constraint) which is handed to R4 as a blocking fix.
