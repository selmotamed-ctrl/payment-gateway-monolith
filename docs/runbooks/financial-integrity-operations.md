# Financial Integrity Operations Runbook

## 1. Running a Read-Only Integrity Audit

```bash
# Non-persisted JSON check (safe on Live or Sandbox)
core-rs ledger audit --json

# Persisted audit run updating financial_integrity_audit_runs / financial_integrity_findings
core-rs ledger audit --persist --json
```

Audits are strictly read-only with respect to `journal_entries`, `journal_lines`, `gl_accounts` and `gl_account_shards`. Scoped audits (`AuditMode::Scoped`) leave unrelated `OPEN` findings untouched; only `AuditMode::Full` updates aggregate `HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED` coverage.

## 2. Investigating an Incorrect Wallet Balance

1. Open **Admin → Finance → Financial Integrity** (`/finance/integrity`, or `/sandbox/mirror/finance/integrity` for Sandbox).
2. Filter by `currency`, `status` (`OPEN`, `CORRECTION_PENDING`, `CORRECTED`, `UNRESOLVED`), `severity` (`P0`–`INFO`), `merchantId` or `walletId`.
3. Never sum exposure amounts across different currencies.
4. Click the payment reference to inspect **Attempt Detail → Financials → Wallet posting verification**, which compares intended vs actual wallet/GL account IDs, amounts, journal entry and linked corrections (redacted for `RESTRICTED` principals).
5. Open **Wallet Detail → Overview → Financial integrity** and **Journal Entry Detail** to confirm exact `gl_account_id`, `wallet_id`, `lifecycle_status`, `env` and per-line `verificationStatus`.

## 3. Differentiating Projection Drift from Economic Posting Errors

- **Projection drift (`PARITY` / `GAP`):** Journal lines are posted to the exact intended `gl_account_id`, but `gl_account_shards.current_balance` or `line_seq` diverges from the journal sum. Remediate via **GL Account → Repair** (`RECOMPUTE` / `REBASELINE` approval) — never post a compensating journal for pure projection drift.
- **Economic posting error (`PAYMENT_WALLET_ACCOUNT_MISMATCH`):** The journal entry is mathematically balanced (`Σdebit = Σcredit`), yet a line credited/debited the wrong `gl_account_id` (e.g., an archived orphan merchant-owned GL account). Remediate solely through a maker-checker `WALLET_RECLASSIFICATION` adjustment.

## 4. Proposing, Approving, and Verifying a Correction

1. From the finding row in **Financial Integrity**, click **Propose correction** (calls `POST /api/v1/admin/finance/integrity/findings/:id/propose-correction`, requiring `finance:write`).
2. Confirm `source_gl_account_id` (wrong credited account) ≠ `target_gl_account_id` (intended wallet GL account), exact `NUMERIC(18,4)` amount, currency, `original_journal_entry_id` and `finding_id`.
3. Submit for **four-eyes approval** in **Approvals**. An independent checker (`maker ≠ checker`, enforced server-side in `core-rs`) reviews the evidence and approves or rejects.
4. Never self-approve, edit wallet/shard rows directly, or alter/delete posted `journal_entries` / `journal_lines`.
5. After execution, verify:
   - the reclassification journal exists (`Dr wrong GL / Cr intended wallet GL`, identical amount/currency);
   - `PLATFORM_INCOME` and `GATEWAY_FEE_EXPENSE` / `PROVIDER_FEE_EXPENSE` did **not** change;
   - the wallet's shard sum equals its journal sum (`D1–D5` hold);
   - re-running `core-rs ledger audit --persist --json` transitions the finding from `CORRECTION_PENDING` to `CORRECTED`.

## 5. Handling Unresolved Historical Evidence & Recurrence Monitoring

- Journals flagged `HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED` lack sufficient immutable binding evidence to attribute safely to a specific wallet; keep them classified `UNRESOLVED` for manual accounting review rather than guessing.
- Keep `FinancialIntegrityWorker` enabled and monitor **Profitability** audit freshness (`auditRunId`, `auditCutoffAt`, `auditComplete`, `auditFresh`, `openEarningsFindings`). Do not treat stale or incomplete audits as verified.
- Check for archived orphan GL accounts (`lifecycle_status = 'ARCHIVED'`) — new postings targeting archived or mismatched accounts are rejected fail-closed by `pg_ledger`.
