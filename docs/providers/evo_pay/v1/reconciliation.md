<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Reconciliation — Evo Pay

## Settlement statement

| Property | Value |
| :--- | :--- |
| Endpoint | `GET /statement` ([endpoint](endpoints.md)) |
| Formats | `csv`, `json`, `xlsx` |
| CSV columns | `provider_reference`, `our_reference`, `amount`, `fee`, `currency`, `status`, `settled_at` |
| Settled statuses | `PAID`, `SUCCEEDED`, `REFUNDED`, `PARTIALLY_REFUNDED` |
| Default currency | `LYD` |
| CSV contract | RFC 4180 quoting/escaping with CSV formula-injection guard; deterministic header order. |
| Pagination / truncation | {"strategy":"complete statement streamed/keyset-paged by settled_at,id","pageSize":1000,"truncationMetadata":"returned when a page/export is truncated; complete statement endpoint must not silently cap at 1000 lines","cursorParam":"cursor","maxRowLimit":"unbounded for full export; bounded pages for UI","limitParam":"limit","nextCursorField":"next_cursor","truncatedField":"truncated"} |
| Stored artifact | {"stored":false,"checksum":"sha256 (JSON checksum_sha256 + response header X-Statement-SHA256)","fetchEndpoint":"/statement","notes":"Gateway statements are generated on demand from persisted ledger transactions; portal-generated statements persist metadata in fake_statements. Storing full statement bodies requires a schema migration.","contentType":{"csv":"text/csv","json":"application/json","xlsx":"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"}} |

### Query parameters

| Name | Type | Required | Description | Enum |
| :--- | :--- | :--- | :--- | :--- |
| `from` | string | No | Inclusive window start (default now - 30 days). | — |
| `to` | string | No | Inclusive window end (default now). | — |
| `format` | string | No | Response format (default csv). | `csv`, `json`, `xlsx` |

### JSON statement shape

```json
{
  "provider_reference": "FK-DEMO-0001",
  "our_reference": "REF-DEMO-001",
  "amount": "10.5000",
  "fee": "0.1000",
  "currency": "LYD",
  "status": "PAID",
  "settled_at": "2026-12-17T00:00:00.000Z"
}
```

### CSV example

```csv
provider_reference,our_reference,amount,fee,currency,status,settled_at
FK-DEMO-0001,REF-DEMO-001,10.5000,0.1000,LYD,PAID,2026-12-17T00:00:00.000Z
```

## Clearing and settlement

```json
{
  "poolScope": "gateway_code+rail_code+currency",
  "holdTiming": "INITIATE reserves customer funds into a hold; PAID/CAPTURED settles hold and credits merchant clearing pool minus provider fee.",
  "clearingEntries": [
    "CAPTURE",
    "REFUND"
  ],
  "clearingEntrySemantics": "CAPTURE credits merchant clearing pending/settled and records provider fee; REFUND creates a REVERSAL entry and reduces cumulative captured amount.",
  "refundCap": "cumulative refunds <= captured amount",
  "settlement": "merchant clearing pools mark-included/settle with statement artifact references; stored statement lines are immutable.",
  "statusMapForStatement": {
    "PAID": "CAPTURED",
    "SUCCEEDED": "CAPTURED",
    "REFUNDED": "REFUNDED",
    "PARTIALLY_REFUNDED": "PARTIALLY_REFUNDED"
  },
  "statementSchedule": "on-demand statement endpoint and generated artifacts only; no scheduled fetch/poll metadata or automatic provider polling is implemented by the emulator"
}
```

## Reconciliation workflow

1. Fetch the statement for the settlement window in CSV, JSON or XLSX form.
2. Match provider lines by `reference` and `merchantTransInfo.merchantTransID`.
3. Settled statuses are `PAID`, `SUCCEEDED`, `REFUNDED`, `PARTIALLY_REFUNDED`; refunds and reversals are included as negative clearing entries.
4. Compare gateway fees and settlement amounts. `FILE_HASH`-style idempotency prevents duplicate ingestion.
5. Discrepancies are surfaced as reconciliation items/operator cases; the append-only PG ledger is corrected only through approved adjustments, never rewritten.
