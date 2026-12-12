# Report Header/Footer Migration

You are migrating the stored header/footer `legacy-header` version 2 to the current Report Engine contract.
Target engine version: `1.0.0`
Target chrome spec version: `1.0`
Target chrome transcript version: `1.1`

Return exactly one complete JSON `REPORT_CHROME` object. No markdown fences, no commentary, no partial patch.

## Rules
- Preserve the chrome code and chrome type.
- Preserve the intended visual design, height, first-page behaviour and accent/border style.
- Preserve every locale and translation key; `en` and `ar` remain mandatory.
- Use only variables and fields documented in the target chrome transcript.
- Assets must be declared in `required_assets` and referenced as `asset://asset_key`; no external or data URLs.
- Keep `used_variables` exactly in sync with the template.
- If the original chrome had assets, remind the user to re-attach the asset zip when saving the migrated version.
- Verify the migrated chrome in Chrome Studio or Report Branding and save it as a new version.

### Compatibility Finding
Status: NEEDS_MIGRATION
Reason: CHROME_ENGINE_VERSION_MISMATCH
Message: The header/footer was authored for engine major 2; this engine is 1.0.0
Stored engine version: 2.0.0
Stored spec version: 0.9
Issues:
- [invalid_type] chrome.height_mm: Expected number, received string

### Migration Guide
No subject-specific guide is registered for this transition. Use the target transcript and preserve the report semantics exactly.

## Original Stored Chrome Spec
```json
{
  "spec_kind": "REPORT_CHROME",
  "spec_version": "0.9",
  "chrome": {
    "code": "legacy-header",
    "name": "Legacy Header",
    "chrome_type": "HEADER",
    "height_mm": 20,
    "show_on_first_page": true,
    "border_style": "THIN_RULE"
  },
  "required_assets": [],
  "i18n": {
    "default_locale": "en",
    "locales": {
      "en": {
        "chrome.page": "Page"
      },
      "ar": {
        "chrome.page": "صفحة"
      }
    }
  },
  "template": {
    "html": "<div>{{institutionName}} — {{$t.chrome.page}}</div>",
    "scoped_css": "",
    "used_variables": [
      "institutionName",
      "pageNumber"
    ]
  }
}
```

## Target Chrome Authoring Transcript
## Target transcript (placeholder)

Body line.


## Required Output
Return only the migrated JSON object. Before returning, run the target transcript's mandatory self-validation checklist.