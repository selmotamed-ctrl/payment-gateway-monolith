# Report Descriptor Migration

You are migrating the stored report `legacy-merchant-summary` version 7 to the current Report Engine contract.
Target engine version: `1.0.0`
Target report spec version: `1.0`
Target authoring transcript version: `1.1`

Return exactly one complete JSON `REPORT_DESCRIPTOR` object. No markdown fences, no commentary, no partial patch.

## Rules
- Preserve the report's business meaning, datasets, filters, sections and bilingual intent.
- Preserve `report.code`; `report.version` may stay unchanged because saving creates the next stored version.
- Use only models, columns, relations, operators, transforms, sections, variables and limits from the target transcript.
- Do not invent fields, SQL, external URLs, scripts or secrets.
- Keep `i18n.locales.en` and `i18n.locales.ar` complete.
- Do not author headers/footers inside the report spec. Keep the existing chrome selection mode; chrome is a separate workflow.
- Verify the migrated spec in Merchant Report Studio; it may only use merchant-safe models, inputs and assets.

### Compatibility Finding
Status: NEEDS_MIGRATION
Reason: ENGINE_MAJOR_VERSION_MISMATCH
Message: The report was authored for engine major 2; this engine is 1.0.0
Stored engine version: 2.0.0
Stored spec version: 0.9
Issues:
- [invalid_literal] spec_version: Expected "1.0"
- [too_small] sections: Array must contain at least 1 element(s)

### Migration Guide
No subject-specific guide is registered for this transition. Use the target transcript and preserve the report semantics exactly.

## Original Stored Spec
```json
{
  "spec_kind": "REPORT_DESCRIPTOR",
  "spec_version": "0.9",
  "report": {
    "code": "legacy-settlement-report",
    "version": 3,
    "category": "MERCHANT_SETTLEMENT",
    "audience_scope": "BACKOFFICE_INTERNAL",
    "classification": "INTERNAL"
  },
  "inputs": [
    {
      "key": "periodRange",
      "label_i18n_key": "input.period",
      "type": "daterange",
      "required": true
    }
  ],
  "datasets": [
    {
      "dataset_id": "rows",
      "description": "Legacy rows",
      "from_model": "payment_attempts",
      "from_alias": "t0",
      "select": [
        {
          "alias": "count",
          "column": "id",
          "aggregate": "COUNT"
        }
      ],
      "limit": 10
    }
  ],
  "sections": []
}
```

## Target Authoring Transcript
## Target transcript (placeholder)

Body line.


## Required Output
Return only the migrated JSON object. Before returning, run the target transcript's mandatory self-validation checklist.