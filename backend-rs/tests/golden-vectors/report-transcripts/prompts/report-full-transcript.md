# Report Descriptor Migration

You are migrating the stored report `legacy-settlement-report` version 3 to the current Report Engine contract.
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
- Verify the migrated spec in Report Studio; it must pass all five verification layers.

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
# Libyan National Payment Gateway — Dynamic Report Engine AI Authoring Transcript (v1.1)
Generated: `1970-01-01T00:00:00.000Z` | Default Currency: `LYD` | Default Timezone: `Africa/Tripoli` | Spec version: `1.0`

## 1. Output Rules and Mandatory Self-Validation
Return **exactly one JSON object**. No markdown fences, no commentary, no extra files unless the task explicitly asks for an asset bundle.
Run the checklist below before returning. If any item fails, fix the spec and re-check; do not return a spec that fails a check.

### 1.1 Non-negotiable rules
- `spec_kind` MUST be `"REPORT_DESCRIPTOR"` and `spec_version` MUST be `"1.0"`.
- **Bilingual requirement:** populate English (`en`) and Arabic (`ar`) under `i18n.locales`; every referenced `*_i18n_key` must exist non-empty in both.
- Never write raw SQL. Use only the declarative dataset AST.
- Never author headers/footers or `REPORT_CHROME` documents. Use `GLOBAL_DEFAULT` unless the user explicitly asks for no branding (`NONE`).
- `HTML_TEMPLATE` supports ONLY `{{$t.<key>}}` translation tokens and `asset://<asset_key>` image references. It does NOT bind dataset values; any other `{{...}}` token is invalid.
- Do not invent models, columns, relations, enum values, authorities or template tokens.
- If the user did not ask for logos/assets, keep `required_assets` empty and do not reference `asset://`.


### 1.2 Self-validation checklist
1. JSON parses; exactly one object; `spec_kind` and `spec_version` correct.
2. `report.code` is kebab-case and <= 64 chars; `version` >= 1; category/audience/classification are allowed values.
3. `audience_scope` is `MERCHANT_FACING`/`BOTH` → `report.merchant_scope_input_key` points to an `entity_autocomplete` input with source `merchants`.
4. Every translation key used by inputs, section titles/subtitles, KPI labels, table headers, chart labels, vector node/edge labels, image captions and `{{$t.*}}` tokens exists in **every** locale; `report.title` should exist. If the platform header/footer shows `reportSubtitle`, also provide a non-empty `report.subtitle` translation in every locale.
5. Input keys are unique and match the identifier regex; enum inputs list `validation.enum_values`; defaults match the type; `daterange` inputs used for partition filters set `validation.max_range_days` within the model limit.
6. Every `from_model` and join `target_model` is in the catalog below; every column exists on the model/alias you reference; no `FORBIDDEN_SECRET` column is referenced. If a requested field is missing from the base model, join the related model that owns it (for example wallet currency for cashout requests) instead of inventing a column.
7. Every join uses a relation listed on the base model and a unique alias. Any select/predicate on a joined model sets `table_alias` to that alias.
8. Every table with a **MANDATORY** filter has a bounded predicate on that column, bound to a required `daterange` input (or a bounded literal); no `omit_if_empty` on mandatory filters.
9. Models with **INDEXED FILTER REQUIRED** have at least one indexed predicate (id, merchant_id, status, created_at, ...).
10. `group_by`/`order_by`/`window_fields` reference select or window aliases (preferred) or base-model columns; with `GROUP BY`, order/window references must be grouped aliases.
11. `having[].select_alias` is an aggregate alias.
12. Every transform references an existing dataset or earlier transform output; `output_dataset_id` values are unique; COMPUTE_COLUMN adds a column to `target_dataset_id` (it has NO `output_dataset_id`) and has `right_operand` unless the formula is `PERCENTAGE_SHARE`.
13. Every section dataset/field exists after transforms (select aliases + window aliases + transform outputs); section ids are unique.
14. `CHART` has a `title_i18n_key`; `width_percent` 30-100; series fields exist; pie/donut use a category x-field.
15. `DATA_TABLE` column widths are sensible and sum to <= 100; use short headers; do not exceed 8-10 columns unless the user asks for a wide table. `badge_tone_map` values are NEUTRAL/SUCCESS/WARNING/DANGER/INFO (never PRIMARY). Every table and chart has a descriptive `subtitle_i18n_key`.
16. `VECTOR_DRAW` node coordinates fit inside `view_box`; every node id referenced by an edge exists.
17. No unsafe HTML/CSS: no `<script>`, `<style>` outside `scoped_css`, event handlers, iframes, external URLs, `javascript:`/`data:` hrefs, or foreign SVG namespaces/C2PA metadata.
18. Every `asset://` and `COMPARE_WITH_ASSET` asset is declared in `required_assets`; visual assets are images; comparison assets are `application/json` or `text/csv`.
19. `page_layout` margins are within range; header/footer modes are valid and no chrome is authored.
20. The spec respects the complexity budget: prefer one dataset per visual and <= 10 datasets / <= 25 sections for a first version.

### 1.3 Diagnostic code → fix (the Studio returns these)
| Code | Fix |
| :--- | :--- |
| `INVALID_JSON_SYNTAX` | Return parseable JSON with no prose/fences. |
| `SCHEMA_VALIDATION_ERROR` | Fix the named field/type/limit from section 2. |
| `MISSING_I18N_KEY_FOR_LOCALE` | Add the named key to every locale. |
| `MISSING_DEFAULT_LOCALE_AR` | Add a complete `i18n.locales.ar` dictionary. |
| `UNKNOWN_MODEL` / `MODEL_NOT_REPORTABLE` | Use a model from section 3. |
| `UNKNOWN_COLUMN` | Use a documented column; check spelling. |
| `FORBIDDEN_SECRET_COLUMN` | Remove the secret/credential column. |
| `INVALID_JOIN_RELATION` | Use a relation listed on the base model. |
| `MANDATORY_PARTITION_FILTER_MISSING` | Add the bounded predicate from the model block. |
| `MANDATORY_FILTER_OPERATOR_NOT_ALLOWED` / `MANDATORY_PARTITION_FILTER_UNBOUNDED` | Use `between` or a gte+lte pair bound to the same daterange input. |
| `PARTITION_DATE_RANGE_UNBOUNDED` | Set `validation.max_range_days` within the model limit. |
| `INDEXED_FILTER_REQUIRED` | Add an indexed predicate (id, status, created_at, merchant_id). |
| `BETWEEN_REQUIRES_DATERANGE` / `UNKNOWN_INPUT_BINDING` | Bind `between` to a daterange input; declare the input. |
| `MERCHANT_SCOPE_INPUT_MISSING` / `MERCHANT_SCOPE_INPUT_INVALID` | Add a merchants entity_autocomplete input and set `merchant_scope_input_key`. |
| `MERCHANT_ISOLATION_FILTER_MISSING` | Filter every merchant-scopable model/alias by the scope input. |
| `MERCHANT_MODEL_OUT_OF_SCOPE` | Remove non-scopable models from a merchant-facing report. |
| `UNKNOWN_SECTION_DATASET` / `UNKNOWN_SECTION_FIELD` | Use a dataset/field produced by `datasets` or `transforms`. |
| `DUPLICATE_DATASET_ID` / `DUPLICATE_SECTION_ID` | Make ids unique. |
| `UNKNOWN_TRANSFORM_DATASET` | Reference a declared dataset or earlier transform output. |
| `UNSUPPORTED_TEMPLATE_TOKEN` | Use only `{{$t.key}}` or `asset://key` in HTML templates. |
| `UNSAFE_HTML_TAG_FORBIDDEN` / `UNSAFE_HTML_ATTRIBUTE_FORBIDDEN` | Remove scripts/external URIs/foreign SVG metadata. |
| `REQUIRED_ASSET_MISSING_FROM_ZIP` | Include the exact flat `file_name` in the `.zip`, or remove the asset. |
| `UNKNOWN_IMAGE_ASSET` / `UNKNOWN_COMPARISON_ASSET` | Declare the asset in `required_assets`. |
| `COMPARISON_ASSET_MIME_INVALID` / `VISUAL_ASSET_MIME_INVALID` | Use JSON/CSV for baselines and an image MIME for visuals. |
| `QUERY_COST_EXCEEDED` / `SEQUENTIAL_SCAN_DETECTED` | Add selective indexed predicates; use shards/pre-aggregated models when available. |
| `QUERY_COMPILATION_FAILED` / `DRY_RUN_EXECUTION_FAILED` | Re-check every model, alias, column, relation and binding. |

## 2. Exact Contract and Hard Limits
Every field below is validated. Values outside a limit are rejected, not clamped.

| Field | Rule |
| :--- | :--- |
| `report.code` | ^[a-z0-9]+(-[a-z0-9]+)*$, 3-64 chars, kebab-case |
| `report.version` | integer >= 1 (the server may assign the next version) |
| `report.category` | FINANCE_LEDGER, MERCHANT_SETTLEMENT, RECONCILIATION, COMPLIANCE_AML, GATEWAY_PERFORMANCE, OPERATIONS_SUPPORT, SECURITY_AUDIT |
| `report.audience_scope` | BACKOFFICE_INTERNAL, MERCHANT_FACING, BOTH |
| `report.classification` | INTERNAL, MERCHANT_CONFIDENTIAL, REGULATORY_RESTRICTED |
| `page_layout.paper_size` | A4, LETTER, LEGAL (use A4 by default) |
| `page_layout.orientation` | PORTRAIT, LANDSCAPE |
| `page_layout.margins_mm` | top/bottom 10-50, left/right 8-40 (defaults 26/24/14/14) |
| `page_layout.header_mode` / `footer_mode` | GLOBAL_DEFAULT, SPECIFIC_CHROME_CODE, INLINE_SPEC, NONE |
| `inputs` | <= 20; key must match ^[a-zA-Z][a-zA-Z0-9_]*$ and be <= 48 chars; keys unique |
| `inputs[].layout_col_span` | integer 3-12 (default 6) |
| `datasets` | 1-64; `dataset_id` matches ^[a-zA-Z][a-zA-Z0-9_]*$; ids unique |
| `datasets[].select` | 1-40; aliases unique and match ^[a-zA-Z][a-zA-Z0-9_]*$ |
| `datasets[].joins` | <= 6; alias unique; relation must exist on the base model |
| `datasets[].group_by` | <= 15 |
| `datasets[].having` | <= 5; alias must be an aggregate |
| `datasets[].window_fields` | <= 5 |
| `datasets[].order_by` | <= 5 |
| `datasets[].limit` | integer 1-10000 (default 1000) |
| `transforms` | <= 64; every `output_dataset_id` must be unique |
| `sections` | 1-128; `section_id` unique |
| `DATA_TABLE.columns` | 1-25 |
| `KPI_GRID.cards` | 1-12; `columns` 2-3 (max 3 per row on A4) |
| `CHART.series` | 1-8; `height_mm` 35-180; `width_percent` 30-100 |
| `VECTOR_DRAW.nodes` | <= 40; `edges` <= 60; `height_mm` 25-180 |
| `required_assets` | <= 20; `asset_key` and flat `file_name` |
| `i18n.locales` | MUST contain non-empty `en` and `ar` dictionaries |

**Required shape:**
```json
{
  "spec_kind": "REPORT_DESCRIPTOR",
  "spec_version": "1.0",
  "report": {
    "code": "kebab-case-code",
    "version": 1,
    "category": "GATEWAY_PERFORMANCE",
    "audience_scope": "BACKOFFICE_INTERNAL",
    "classification": "INTERNAL"
  },
  "page_layout": {
    "paper_size": "A4",
    "orientation": "PORTRAIT",
    "margins_mm": {
      "top": 26,
      "right": 14,
      "bottom": 24,
      "left": 14
    },
    "header_mode": "GLOBAL_DEFAULT",
    "footer_mode": "GLOBAL_DEFAULT",
    "allow_runtime_chrome_selection": true,
    "global_scoped_css": ""
  },
  "required_assets": [],
  "suggested_access": {
    "roles": [],
    "authorities": []
  },
  "i18n": {
    "default_locale": "en",
    "prompt_user_when_multi_locale": true,
    "locales": {
      "en": {},
      "ar": {}
    }
  },
  "inputs": [],
  "datasets": [
    {
      "dataset_id": "example",
      "description": "Example",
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
  "transforms": [],
  "sections": []
}
```

**Report families (choose the closest category):**
- Finance/ledger: `FINANCE_LEDGER`, authority `finance:read`.
- Merchant settlement/balances: `MERCHANT_SETTLEMENT`, authority `merchant:read`.
- Reconciliation: `RECONCILIATION`, authority `reconciliation:read`.
- AML/compliance: `COMPLIANCE_AML`, authorities `aml:read`, `compliance:read` (confidential).
- Gateway/rail performance: `GATEWAY_PERFORMANCE`, authority `gateway:read`.
- Support/incidents/cases: `OPERATIONS_SUPPORT`, authority `operator:read`.
- Audit/security: `SECURITY_AUDIT`, authority `security:read`.

## 3. Reportable Models, Columns and Query Rules
Only these business models are reportable. Engine-internal, authentication, queue, backup and gateway-configuration tables are intentionally excluded.

### 3.1 Model index
- `MERCHANTS`: `merchants`, `applications`, `merchant_webhook_endpoints`, `merchant_webhook_deliveries`, `pos_terminals`, `pos_screens`, `join_requests`, `kyb_documents`, `kyb_revalidation_requests`, `merchant_report_chrome_specs`
- `SECURITY_AUDIT`: `users`, `audit_log`, `audit_chain_anchors`
- `PAYMENTS`: `wallets`, `payment_links`, `cashout_requests`, `payment_attempts`, `disputes`, `dispute_attachments`
- `LEDGER`: `gl_accounts`, `journal_entries`, `journal_lines`, `commission_profiles`, `adjustments`, `gl_account_shards`
- `OPERATIONS`: `velocity_rules`, `approval_requests`, `attempt_groups`, `attempt_step_logs`, `inbound_events`, `operator_cases`, `operator_case_events`, `operator_case_links`, `background_jobs`, `route_health_events`, `route_health_probes`, `detail_change_logs`, `beneficial_owners`, `incidents`, `incident_timeline_entries`, `incident_responders`, `incident_action_items`, `incident_links`, `incident_communications`, `external_filing_adapters`, `external_submissions`, `notifications`, `platform_setting_secrets`, `communication_channel_status`, `oauth_states`, `oauth_login_tickets`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`, `storage_objects`, `storage_object_locks`, `storage_object_access_logs`, `report_asset_bundle_entries`, `system_execution_plane`, `sandbox_sync_audits`, `academy_certificates`
- `COMPLIANCE_AML`: `aml_cases`, `aml_screenings`, `aml_screening_matches`, `aml_rules`, `reporting_rules`, `regulatory_reports`, `regulatory_report_schemas`, `regulatory_report_outputs`, `aml_case_evidence`
- `GATEWAYS`: `gateways`, `gateway_versions`, `rails`, `rail_routes`, `gateway_inquiry_schedules`, `gateway_health_samples`
- `RECONCILIATION`: `statement_sources`, `reconciliation_runs`, `reconciliation_items`

### 3.2 Model catalog
### `merchants` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `version` (int; NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `legal_name` (string; NOT NULL)
  - `trade_name` (string; NOT NULL)
  - `display_name` (string)
  - `logo_url` (string)
  - `support_email` (string; PII_MASKED)
  - `support_phone` (string; PII_MASKED)
  - `tax_id` (string; INDEXED)
  - `registration_no` (string; INDEXED)
  - `business_category` (string)
  - `status` (enum:MerchantStatus {PENDING | ACTIVE | SUSPENDED | REJECTED | CLOSED}; INDEXED, NOT NULL)
  - `kyb_status` (enum:KybStatus {UNVERIFIED | PENDING | VERIFIED | REJECTED}; INDEXED, NOT NULL)
  - `risk_tier` (enum:RiskTier {LOW | STANDARD | HIGH}; INDEXED, NOT NULL)
  - `onboarding_channel` (string; NOT NULL)
  - `country` (string; NOT NULL)
  - `contact_phone` (string; INDEXED, PII_MASKED)
  - `contact_email` (string; INDEXED, PII_MASKED)
  - `activated_at` (datetime)
  - `suspended_at` (datetime)
  - `suspension_reason_code` (string)
  - `suspension_notes` (string)
  - `closed_at` (datetime)
  - `closed_reason_code` (string)
  - `closed_notes` (string)
  - `commission_receivable_ceiling` (decimal)
  - `negative_balance_ceiling` (decimal; NOT NULL)
  - `payout_bank_details_json` (json; PII_MASKED)
  - `next_kyb_review_at` (datetime; INDEXED)
- Relations (for joins):
  - `users` -> `users` (ONE_TO_MANY; `id = merchant_id`)
  - `applications` -> `applications` (ONE_TO_MANY; `id = merchant_id`)
  - `wallets` -> `wallets` (ONE_TO_MANY; `id = merchant_id`)
  - `commissionProfiles` -> `commission_profiles` (ONE_TO_MANY; `id = merchant_id`)
  - `cashoutRequests` -> `cashout_requests` (ONE_TO_MANY; `id = merchant_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = merchant_id`)
  - `detailChangeLogs` -> `detail_change_logs` (ONE_TO_MANY; `id = merchant_id`)
  - `joinRequests` -> `join_requests` (ONE_TO_MANY; `id = merchant_id`)
  - `kybDocuments` -> `kyb_documents` (ONE_TO_MANY; `id = merchant_id`)
  - `kybRevalidationRequests` -> `kyb_revalidation_requests` (ONE_TO_MANY; `id = merchant_id`)
  - `beneficialOwners` -> `beneficial_owners` (ONE_TO_MANY; `id = merchant_id`)
  - `notifications` -> `notifications` (ONE_TO_MANY; `id = recipient_merchant_id`)
  - `webhookEndpoints` -> `merchant_webhook_endpoints` (ONE_TO_MANY; `id = merchant_id`)
  - `webhookDeliveries` -> `merchant_webhook_deliveries` (ONE_TO_MANY; `id = merchant_id`)
  - `disputeAttachments` -> `dispute_attachments` (ONE_TO_MANY; `id = merchant_id`)

### `users` — SECURITY_AUDIT
- Access: authorities `security:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED)
  - `email` (string; INDEXED, PII_MASKED, NOT NULL)
  - `phone` (string; PII_MASKED)
  - `role` (enum:UserRole {GATEWAY_ADMIN | SECURITY_ADMIN | FINANCE | OPERATOR | COMPLIANCE | MLRO | SUPPORT | MERCHANT_ADMIN | MERCHANT_STAFF | MERCHANT_CASHIER}; INDEXED, NOT NULL)
  - `authorities_map` (json; PII_MASKED, NOT NULL)
  - `app_scope_ids` (json; PII_MASKED)
  - `is_maker` (boolean; NOT NULL)
  - `is_checker` (boolean; NOT NULL)
  - `mfa_required` (boolean; NOT NULL)
  - `sessions_invalid_before` (datetime)
  - `invitation_expires_at` (datetime)
  - `invited_by` (uuid; INDEXED)
  - `status` (enum:UserStatus {INVITED | ACTIVE | SUSPENDED | DISABLED}; INDEXED, NOT NULL)
  - `academy_progress_json` (json; PII_MASKED)
- Relations (for joins):
  - `academyCertificates` -> `academy_certificates` (ONE_TO_MANY; `id = user_id`)
  - `academyCertificatesRevoked` -> `academy_certificates` (ONE_TO_MANY; `id = revoked_by_user_id`)
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `createdGatewayVersions` -> `gateway_versions` (ONE_TO_MANY; `id = created_by`)
  - `makerApprovalRequests` -> `approval_requests` (ONE_TO_MANY; `id = maker_user_id`)
  - `checkerApprovalRequests` -> `approval_requests` (ONE_TO_MANY; `id = checker_user_id`)
  - `amlCases` -> `aml_cases` (ONE_TO_MANY; `id = assigned_reviewer_id`)
  - `amlScreeningDispositions` -> `aml_screening_matches` (ONE_TO_MANY; `id = disposition_by`)
  - `submittedJoinRequests` -> `join_requests` (ONE_TO_MANY; `id = submitted_by_user_id`)
  - `assignedJoinRequests` -> `join_requests` (ONE_TO_MANY; `id = assigned_reviewer_id`)
  - `reviewedKybDocuments` -> `kyb_documents` (ONE_TO_MANY; `id = reviewed_by`)
  - `uploadedKybDocuments` -> `kyb_documents` (ONE_TO_MANY; `id = uploaded_by`)
  - `kybRevalidationRequests` -> `kyb_revalidation_requests` (ONE_TO_MANY; `id = requested_by`)
  - `invitedUsers` -> `users` (ONE_TO_MANY; `id = invited_by`)
  - `invitedBy` -> `users` (MANY_TO_ONE; `invited_by = id`)
  - `assignedOperatorCases` -> `operator_cases` (ONE_TO_MANY; `id = assignee_user_id`)
  - `resolvedOperatorCases` -> `operator_cases` (ONE_TO_MANY; `id = resolved_by_user_id`)
  - `scheduledGatewayInquiries` -> `gateway_inquiry_schedules` (ONE_TO_MANY; `id = scheduled_by_user_id`)
  - `cancelledGatewayInquiries` -> `gateway_inquiry_schedules` (ONE_TO_MANY; `id = cancelled_by_user_id`)
  - `detailChangeLogs` -> `detail_change_logs` (ONE_TO_MANY; `id = actor_id`)
  - `auditLogs` -> `audit_log` (ONE_TO_MANY; `id = actor_id`)
  - `notifications` -> `notifications` (ONE_TO_MANY; `id = recipient_user_id`)
  - `oauthLoginTickets` -> `oauth_login_tickets` (ONE_TO_MANY; `id = user_id`)

### `applications` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `name` (string; NOT NULL)
  - `business_use_description` (string)
  - `expected_monthly_volume` (decimal; NOT NULL)
  - `expected_monthly_volume_minor` (bigint; minor scale 1000, NOT NULL)
  - `assigned_wallet_id` (uuid; INDEXED, NOT NULL)
  - `rail_whitelist` (json)
  - `redirect_domain_allowlist` (json)
  - `status` (enum:ApplicationStatus {DRAFT | PENDING | ACTIVE | SUSPENDED | CLOSED}; INDEXED, NOT NULL)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `assignedWallet` -> `wallets` (MANY_TO_ONE; `assigned_wallet_id = id`)
  - `posTerminals` -> `pos_terminals` (ONE_TO_MANY; `id = application_id`)
  - `webhookEndpoints` -> `merchant_webhook_endpoints` (ONE_TO_MANY; `id = application_id`)
  - `paymentLinks` -> `payment_links` (ONE_TO_MANY; `id = application_id`)
  - `commissionProfiles` -> `commission_profiles` (ONE_TO_MANY; `id = application_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = application_id`)

### `merchant_webhook_endpoints` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `application_id` (uuid; INDEXED, NOT NULL)
  - `url` (string; NOT NULL)
  - `description` (string)
  - `event_types` (json; NOT NULL)
  - `status` (string; INDEXED, NOT NULL)
  - `disabled_reason` (string)
  - `disabled_at` (datetime)
  - `previous_secret_expires_at` (datetime)
  - `secret_rotated_at` (datetime)
  - `failing_since` (datetime)
  - `last_success_at` (datetime)
  - `last_failure_at` (datetime)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `application` -> `applications` (MANY_TO_ONE; `application_id = id`)
  - `deliveries` -> `merchant_webhook_deliveries` (ONE_TO_MANY; `id = endpoint_id`)

### `merchant_webhook_deliveries` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `endpoint_id` (uuid; INDEXED, NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `event_id` (string; INDEXED, NOT NULL)
  - `event_type` (string; NOT NULL)
  - `body` (string; NOT NULL)
  - `status` (string; INDEXED, NOT NULL)
  - `attempts` (int; NOT NULL)
  - `next_attempt_at` (datetime)
  - `last_attempt_at` (datetime)
  - `last_status_code` (int)
  - `last_latency_ms` (int)
  - `last_error` (string)
  - `delivered_at` (datetime)
  - `parked_at` (datetime)
  - `park_reason` (string)
- Relations (for joins):
  - `endpoint` -> `merchant_webhook_endpoints` (MANY_TO_ONE; `endpoint_id = id`)
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)

### `wallets` — PAYMENTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `gl_account_id` (uuid; INDEXED, NOT NULL)
  - `currency` (string; NOT NULL)
  - `name` (string)
  - `status` (enum:WalletStatus {PENDING | ACTIVE | FROZEN | CLOSED}; INDEXED, NOT NULL)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `glAccount` -> `gl_accounts` (MANY_TO_ONE; `gl_account_id = id`)
  - `applications` -> `applications` (ONE_TO_MANY; `id = assigned_wallet_id`)
  - `paymentLinks` -> `payment_links` (ONE_TO_MANY; `id = wallet_id`)
  - `cashoutRequests` -> `cashout_requests` (ONE_TO_MANY; `id = wallet_id`)

### `payment_links` — PAYMENTS
- Access: authorities `merchant:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `key` (string; INDEXED, NOT NULL)
  - `title` (string)
  - `description` (string)
  - `application_id` (uuid; INDEXED, NOT NULL)
  - `wallet_id` (uuid; INDEXED, NOT NULL)
  - `amount` (decimal; NOT NULL)
  - `amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `currency` (string; NOT NULL)
  - `fee_bearer` (enum:FeeBearer {MERCHANT_ABSORBS | PAYER_SURCHARGE | SPLIT}; NOT NULL)
  - `split_ratio_json` (json)
  - `infinite_use` (boolean; NOT NULL)
  - `use_count` (int; NOT NULL)
  - `confirmed_count` (int; NOT NULL)
  - `active_locked_count` (int; NOT NULL)
  - `redirect_url` (string)
  - `rail_whitelist` (json)
  - `env` (enum:GatewayEnvironmentType {SANDBOX | LIVE}; INDEXED, NOT NULL)
  - `state` (enum:PaymentLinkState {PENDING | COMPLETED | EXPIRED | CANCELLED}; INDEXED, NOT NULL)
  - `expires_at` (datetime)
- Relations (for joins):
  - `application` -> `applications` (MANY_TO_ONE; `application_id = id`)
  - `wallet` -> `wallets` (MANY_TO_ONE; `wallet_id = id`)
  - `attemptGroups` -> `attempt_groups` (ONE_TO_MANY; `id = link_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = link_id`)

### `pos_terminals` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `application_id` (uuid; INDEXED, NOT NULL)
  - `name` (string; NOT NULL)
  - `location` (string)
  - `status` (enum:PosStatus {ACTIVE | INACTIVE | BLOCKED}; INDEXED, NOT NULL)
- Relations (for joins):
  - `application` -> `applications` (MANY_TO_ONE; `application_id = id`)
  - `screens` -> `pos_screens` (ONE_TO_MANY; `id = pos_id`)

### `pos_screens` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `pos_id` (uuid; INDEXED, NOT NULL)
  - `screen_code` (string; INDEXED, NOT NULL)
  - `realtime_room_id` (string)
  - `last_active_at` (datetime)
- Relations (for joins):
  - `pos` -> `pos_terminals` (MANY_TO_ONE; `pos_id = id`)

### `gl_accounts` — LEDGER
- Access: authorities `finance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `account_type` (enum:GlAccountType {TREASURY | GATEWAY_CLEARING | MERCHANT_WALLET | PLATFORM_INCOME | PROVIDER_FEE_EXPENSE | GATEWAY_FEE_EXPENSE | GATEWAY_FEE_ACCRUAL | COMMISSION_RECEIVABLE | AML_HOLD | CHARGEBACK_RESERVE | SUSPENSE}; INDEXED, NOT NULL)
  - `owner_id` (string; INDEXED)
  - `gateway_id` (uuid; INDEXED)
  - `credential_set_id` (uuid; INDEXED)
  - `env` (string; INDEXED)
  - `currency` (string; NOT NULL)
  - `shard_count` (int; NOT NULL)
  - `shard_scaled_at` (datetime)
  - `seed_key` (string; INDEXED)
- Relations (for joins):
  - `wallet` -> `wallets` (ONE_TO_ONE; `id = gl_account_id`)
  - `gateway` -> `gateways` (MANY_TO_ONE; `gateway_id = id`)
  - `journalLines` -> `journal_lines` (ONE_TO_MANY; `id = gl_account_id`)
  - `adjustments` -> `adjustments` (ONE_TO_MANY; `id = target_gl_account_id`)
  - `shards` -> `gl_account_shards` (ONE_TO_MANY; `id = gl_account_id`)

### `journal_entries` — LEDGER
- Access: authorities `finance:read`
- Merchant scopable: no (back-office only).
  - **MANDATORY:** filter `created_at` with op `between` or `gte`+`lte` pair; range <= 180 days. journal_entries is a large history table; a bounded created_at range keeps the report query indexed.
- **INDEXED FILTER REQUIRED:** include at least one predicate on an INDEXED column.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `ref_type` (enum:JournalRefType {PAYMENT_ATTEMPT | ADJUSTMENT | AML_RELEASE | AML_VOID | SETTLEMENT_SWEEP | FEE_VARIANCE | COMMISSION_NETTING | DISPUTE_OUTCOME}; INDEXED, NOT NULL)
  - `ref_id` (string; INDEXED, NOT NULL)
  - `description` (string; NOT NULL)
- Relations (for joins):
  - `journalLines` -> `journal_lines` (ONE_TO_MANY; `id = entry_id`)
  - `adjustments` -> `adjustments` (ONE_TO_MANY; `id = journal_entry_id`)
  - `amlCases` -> `aml_cases` (ONE_TO_MANY; `id = hold_journal_entry_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = ledger_entry_id`)

### `journal_lines` — LEDGER
- Access: authorities `finance:read`
- Merchant scopable: no (back-office only).
  - **MANDATORY:** filter `created_at` with op `between` or `gte`+`lte` pair; range <= 366 days. journal_lines is monthly range-partitioned by created_at; queries without a bounded created_at range scan all 72+ partitions.
- **INDEXED FILTER REQUIRED:** include at least one predicate on an INDEXED column.
- **PARTITIONED BY:** `created_at`.
- Columns:
  - `id` (uuid; NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `entry_id` (uuid; INDEXED, NOT NULL)
  - `gl_account_id` (uuid; INDEXED, NOT NULL)
  - `direction` (enum:JournalDirection {DEBIT | CREDIT}; NOT NULL)
  - `amount` (decimal; NOT NULL)
  - `amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `shard_id` (int; INDEXED, NOT NULL)
  - `shard_seq` (bigint; INDEXED, NOT NULL)
- Relations (for joins):
  - `entry` -> `journal_entries` (MANY_TO_ONE; `entry_id = id`)
  - `glAccount` -> `gl_accounts` (MANY_TO_ONE; `gl_account_id = id`)

### `commission_profiles` — LEDGER
- Access: authorities `finance:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED)
  - `application_id` (uuid; INDEXED)
  - `rail_code` (string; NOT NULL)
  - `calc_type` (enum:CommissionCalcType {FLAT | PERCENTAGE | TIERED | HYBRID}; NOT NULL)
  - `flat_fee` (decimal; NOT NULL)
  - `flat_fee_minor` (bigint; minor scale 1000, NOT NULL)
  - `percentage_rate` (decimal; NOT NULL)
  - `tiers_json` (json)
  - `min_fee` (decimal; NOT NULL)
  - `min_fee_minor` (bigint; minor scale 1000, NOT NULL)
  - `max_fee` (decimal)
  - `max_fee_minor` (bigint; minor scale 1000)
  - `fee_bearer_default` (enum:FeeBearer {MERCHANT_ABSORBS | PAYER_SURCHARGE | SPLIT}; NOT NULL)
  - `rounding_mode` (string; NOT NULL)
  - `effective_from` (datetime; NOT NULL)
  - `effective_to` (datetime)
  - `version` (int; NOT NULL)
  - `approval_request_id` (uuid; INDEXED)
  - `seed_key` (string; INDEXED)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `application` -> `applications` (MANY_TO_ONE; `application_id = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = commission_profile_id`)

### `velocity_rules` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `scope_type` (enum:VelocityScopeType {END_CLIENT_IP | END_CLIENT_PHONE | END_CLIENT_CARD | MERCHANT | APPLICATION | RAIL | LINK}; INDEXED, NOT NULL)
  - `scope_value` (string; INDEXED)
  - `window_seconds` (int; NOT NULL)
  - `max_count` (int; NOT NULL)
  - `max_amount` (decimal)
  - `max_amount_minor` (bigint; minor scale 1000)
  - `action` (enum:VelocityAction {REJECT | FLAG}; NOT NULL)
  - `active` (boolean; INDEXED, NOT NULL)
  - `version` (int; NOT NULL)
  - `effective_from` (datetime; NOT NULL)
  - `effective_to` (datetime)
  - `approval_request_id` (uuid; INDEXED)
- Relations (for joins):
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)

### `aml_cases` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `subject_type` (enum:AmlSubjectType {MERCHANT | END_CLIENT | PAYMENT_ATTEMPT | BENEFICIAL_OWNER}; INDEXED, NOT NULL)
  - `subject_id` (string; INDEXED, NOT NULL)
  - `trigger_reason` (string; NOT NULL)
  - `severity` (enum:AmlSeverity {LOW | MEDIUM | HIGH | CRITICAL}; INDEXED, NOT NULL)
  - `severity_inputs_json` (json; NOT NULL)
  - `screening_id` (uuid; INDEXED)
  - `rule_id` (uuid; INDEXED)
  - `rule_version` (int)
  - `hold_journal_entry_id` (uuid; INDEXED)
  - `status` (enum:AmlCaseStatus {OPEN | IN_REVIEW | PENDING_CHECKER | RELEASED | REJECTED_VOID | FROZEN | ESCALATED_STR}; INDEXED, NOT NULL)
  - `sla_due_at` (datetime; INDEXED)
  - `assigned_reviewer_id` (uuid; INDEXED)
  - `regulatory_report_id` (string)
  - `confidential` (boolean; NOT NULL)
  - `reviewer_notes` (string)
- Relations (for joins):
  - `screening` -> `aml_screenings` (MANY_TO_ONE; `screening_id = id`)
  - `rule` -> `aml_rules` (MANY_TO_ONE; `rule_id = id`)
  - `holdJournalEntry` -> `journal_entries` (MANY_TO_ONE; `hold_journal_entry_id = id`)
  - `assignedReviewer` -> `users` (MANY_TO_ONE; `assigned_reviewer_id = id`)
  - `regulatoryReports` -> `regulatory_reports` (ONE_TO_MANY; `id = aml_case_id`)
  - `evidence` -> `aml_case_evidence` (ONE_TO_MANY; `id = aml_case_id`)

### `adjustments` — LEDGER
- Access: authorities `finance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `type` (enum:AdjustmentType {CHARGEBACK | REFUND | MANUAL_CREDIT | MANUAL_DEBIT | CORRECTION | CASHOUT_SUBTRACTION}; INDEXED, NOT NULL)
  - `target_gl_account_id` (uuid; INDEXED, NOT NULL)
  - `source_attempt_id` (uuid; INDEXED)
  - `dispute_id` (uuid; INDEXED)
  - `drafted_by_system` (boolean; NOT NULL)
  - `amount` (decimal; NOT NULL)
  - `amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `reverse_commission` (boolean; NOT NULL)
  - `reason` (string; NOT NULL)
  - `external_dispute_ref` (string)
  - `provider_refund_ref` (string)
  - `state` (enum:AdjustmentState {DRAFT | PENDING_REVIEW | APPROVED | EXECUTING | EXECUTED | REJECTED}; INDEXED, NOT NULL)
  - `journal_entry_id` (uuid; INDEXED)
- Relations (for joins):
  - `targetGlAccount` -> `gl_accounts` (MANY_TO_ONE; `target_gl_account_id = id`)
  - `sourceAttempt` -> `payment_attempts` (MANY_TO_ONE; `source_attempt_id = id`)
  - `dispute` -> `disputes` (MANY_TO_ONE; `dispute_id = id`)
  - `cashoutRequests` -> `cashout_requests` (ONE_TO_MANY; `id = adjustment_id`)
  - `journalEntry` -> `journal_entries` (MANY_TO_ONE; `journal_entry_id = id`)

### `cashout_requests` — PAYMENTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `wallet_id` (uuid; INDEXED, NOT NULL)
  - `amount` (decimal; NOT NULL)
  - `amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `destination_bank_json` (json; PII_MASKED, NOT NULL)
  - `state` (enum:CashoutState {PENDING | REJECTED | PROCESSING | COMPLETE | SUBTRACTED}; INDEXED, NOT NULL)
  - `adjustment_id` (uuid; INDEXED)
  - `idempotency_key` (string; INDEXED)
  - `requested_by_user_id` (uuid)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `wallet` -> `wallets` (MANY_TO_ONE; `wallet_id = id`)
  - `adjustment` -> `adjustments` (MANY_TO_ONE; `adjustment_id = id`)

### `approval_requests` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `subject_type` (string; INDEXED, NOT NULL)
  - `subject_id` (string; INDEXED, NOT NULL)
  - `payload_diff_json` (json; NOT NULL)
  - `maker_reason` (string)
  - `mode` (enum:ApprovalMode {STANDARD | EMERGENCY_RATIFICATION}; NOT NULL)
  - `base_version` (int)
  - `expires_at` (datetime)
  - `ratify_due_at` (datetime)
  - `maker_user_id` (uuid; INDEXED, NOT NULL)
  - `checker_user_id` (uuid; INDEXED)
  - `state` (enum:ApprovalState {DRAFT | PENDING_REVIEW | APPROVED | EXECUTED | REJECTED | EXPIRED}; INDEXED, NOT NULL)
  - `rejection_reason` (string)
  - `risk_acceptance_note` (string)
- Relations (for joins):
  - `maker` -> `users` (MANY_TO_ONE; `maker_user_id = id`)
  - `checker` -> `users` (MANY_TO_ONE; `checker_user_id = id`)
  - `commissionProfiles` -> `commission_profiles` (ONE_TO_MANY; `id = approval_request_id`)
  - `velocityRules` -> `velocity_rules` (ONE_TO_MANY; `id = approval_request_id`)
  - `gatewayVersions` -> `gateway_versions` (ONE_TO_MANY; `id = approval_request_id`)
  - `amlRules` -> `aml_rules` (ONE_TO_MANY; `id = approval_request_id`)
  - `reportingRules` -> `reporting_rules` (ONE_TO_MANY; `id = approval_request_id`)
  - `regulatoryReports` -> `regulatory_reports` (ONE_TO_MANY; `id = approval_request_id`)
  - `reportingSchemas` -> `regulatory_report_schemas` (ONE_TO_MANY; `id = approval_request_id`)
  - `operatorCases` -> `operator_cases` (ONE_TO_MANY; `id = approval_request_id`)
  - `detailChangeLogs` -> `detail_change_logs` (ONE_TO_MANY; `id = approval_request_id`)
  - `auditLogs` -> `audit_log` (ONE_TO_MANY; `id = approval_request_id`)
  - `joinRequests` -> `join_requests` (ONE_TO_MANY; `id = approval_request_id`)

### `gateways` — GATEWAYS
- Access: authorities `gateway:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `code` (string; INDEXED, NOT NULL)
  - `name` (string; NOT NULL)
  - `operator` (string; NOT NULL)
  - `country` (string; NOT NULL)
  - `aliases` (json; NOT NULL)
  - `kind` (enum:GatewayKind {DIRECT | AGGREGATOR | NATIVE_ADAPTER | INTERNAL}; INDEXED, NOT NULL)
  - `status` (enum:GatewayStatus {DRAFT | SANDBOX_VERIFIED | PENDING_APPROVAL | LIVE | SUSPENDED | RETIRED}; INDEXED, NOT NULL)
  - `active_version_id` (uuid; INDEXED)
  - `verification_state` (enum:GatewayVerificationState {VERIFIED | UNVERIFIED}; INDEXED, NOT NULL)
  - `risk_class` (enum:GatewayRiskClass {NORMAL | HIGH_RISK}; INDEXED, NOT NULL)
  - `metadata` (json)
- Relations (for joins):
  - `versions` -> `gateway_versions` (ONE_TO_MANY; `id = gateway_id`)
  - `activeVersion` -> `gateway_versions` (MANY_TO_ONE; `active_version_id = id`)
  - `clearingAccounts` -> `gl_accounts` (ONE_TO_MANY; `id = gateway_id`)
  - `railRoutes` -> `rail_routes` (ONE_TO_MANY; `id = gateway_id`)
  - `statementSources` -> `statement_sources` (ONE_TO_MANY; `id = gateway_id`)
  - `inboundEvents` -> `inbound_events` (ONE_TO_MANY; `id = gateway_id`)
  - `disputes` -> `disputes` (ONE_TO_MANY; `id = gateway_id`)

### `gateway_versions` — GATEWAYS
- Access: authorities `gateway:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `gateway_id` (uuid; INDEXED, NOT NULL)
  - `version_number` (int; INDEXED, NOT NULL)
  - `content_hash` (string; INDEXED, NOT NULL)
  - `state` (enum:GatewayVersionState {DRAFT | SANDBOX_VERIFIED | PENDING_APPROVAL | LIVE | SUPERSEDED | ROLLED_BACK}; INDEXED, NOT NULL)
  - `created_by` (uuid; INDEXED, NOT NULL)
  - `approval_request_id` (uuid; INDEXED)
  - `change_note` (string)
  - `rollback_version_id` (uuid; INDEXED)
- Relations (for joins):
  - `gateway` -> `gateways` (MANY_TO_ONE; `gateway_id = id`)
  - `activeForGateway` -> `gateways` (ONE_TO_ONE; `id = active_version_id`)
  - `createdBy` -> `users` (MANY_TO_ONE; `created_by = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `rollbackVersion` -> `gateway_versions` (MANY_TO_ONE; `rollback_version_id = id`)
  - `rolledBackVersions` -> `gateway_versions` (ONE_TO_MANY; `id = rollback_version_id`)
  - `attemptStepLogs` -> `attempt_step_logs` (ONE_TO_MANY; `id = gateway_version_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = gateway_version_id`)

### `rails` — GATEWAYS
- Access: authorities `gateway:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `code` (string; INDEXED, NOT NULL)
  - `name_ar` (string; NOT NULL)
  - `name_en` (string; NOT NULL)
  - `logo_asset_id` (uuid; INDEXED)
  - `collection_mode` (enum:CollectionMode {OTP_PULL | REDIRECT | EMBEDDED | PUSH_APPROVAL | QR_DISPLAY | PAY_CODE | DEEP_LINK | MANUAL | HYBRID}; INDEXED, NOT NULL)
  - `sub_modes` (json)
  - `currency` (string; NOT NULL)
  - `min_amount` (decimal; NOT NULL)
  - `min_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `max_amount` (decimal)
  - `max_amount_minor` (bigint; minor scale 1000)
  - `display_order` (int; NOT NULL)
  - `blocked` (boolean; INDEXED, NOT NULL)
  - `capabilities` (json; NOT NULL)
  - `refund_window_days` (int)
  - `instructions_ar` (string)
  - `instructions_en` (string)
  - `help_guide_json` (json)
  - `metadata` (json)
- Relations (for joins):
  - `routes` -> `rail_routes` (ONE_TO_MANY; `id = rail_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = rail_id`)
  - `disputes` -> `disputes` (ONE_TO_MANY; `id = rail_id`)

### `rail_routes` — GATEWAYS
- Access: authorities `gateway:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `rail_id` (uuid; INDEXED, NOT NULL)
  - `gateway_id` (uuid; INDEXED, NOT NULL)
  - `credential_policy` (enum:CredentialPolicy {PLATFORM | MERCHANT_REQUIRED | MERCHANT_OR_PLATFORM}; INDEXED, NOT NULL)
  - `priority` (int; NOT NULL)
  - `routing_strategy` (enum:RoutingStrategy {EFFECTIVE_COST | STRICT_PRIORITY | WEIGHTED}; NOT NULL)
  - `weight` (int; NOT NULL)
  - `cost_model` (json; NOT NULL)
  - `mismatch_policy` (json; NOT NULL)
  - `min_amount` (decimal; NOT NULL)
  - `min_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `max_amount` (decimal)
  - `max_amount_minor` (bigint; minor scale 1000)
  - `daily_cap_amount` (decimal)
  - `daily_cap_amount_minor` (bigint; minor scale 1000)
  - `status` (enum:RouteStatus {ACTIVE | PAUSED | DRAINING}; INDEXED, NOT NULL)
  - `health_state` (enum:HealthState {HEALTHY | DEGRADED | OPEN_BREAKER}; INDEXED, NOT NULL)
  - `health_computed_state` (enum:HealthState {HEALTHY | DEGRADED | OPEN_BREAKER}; NOT NULL)
  - `health_computed_reason` (string)
  - `health_computed_at` (datetime)
  - `health_override_state` (enum:HealthState {HEALTHY | DEGRADED | OPEN_BREAKER}; INDEXED)
  - `health_override_reason` (string)
  - `health_override_set_at` (datetime)
  - `health_override_set_by` (uuid)
  - `health_override_expires_at` (datetime)
  - `health_override_approval_id` (uuid)
  - `health_reason` (string)
  - `health_changed_at` (datetime)
  - `health_consecutive_failures` (int; NOT NULL)
  - `health_probe_successes` (int; NOT NULL)
  - `health_probe_failures` (int; NOT NULL)
  - `health_last_probe_at` (datetime)
  - `health_next_probe_at` (datetime; INDEXED)
  - `maintenance_windows` (json)
  - `scope` (json; NOT NULL)
- Relations (for joins):
  - `rail` -> `rails` (MANY_TO_ONE; `rail_id = id`)
  - `gateway` -> `gateways` (MANY_TO_ONE; `gateway_id = id`)
  - `gatewayHealthSamples` -> `gateway_health_samples` (ONE_TO_MANY; `id = route_id`)
  - `healthEvents` -> `route_health_events` (ONE_TO_MANY; `id = route_id`)
  - `healthProbes` -> `route_health_probes` (ONE_TO_MANY; `id = route_id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = route_id`)

### `statement_sources` — RECONCILIATION
- Access: authorities `reconciliation:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `gateway_id` (uuid; INDEXED, NOT NULL)
  - `type` (enum:StatementSourceType {API | SFTP | UPLOAD}; NOT NULL)
  - `schedule_cron` (string)
  - `parser_config` (json; NOT NULL)
  - `settlement_lag_days` (int; NOT NULL)
  - `dedupe_key_template` (string)
  - `currency` (string; INDEXED)
  - `env` (string)
  - `credential_set_id` (uuid)
- Relations (for joins):
  - `gateway` -> `gateways` (MANY_TO_ONE; `gateway_id = id`)
  - `reconciliationRuns` -> `reconciliation_runs` (ONE_TO_MANY; `id = statement_source_id`)

### `attempt_groups` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `link_id` (uuid; INDEXED, NOT NULL)
  - `customer_fingerprint` (string; INDEXED, NOT NULL)
  - `success_count` (int; NOT NULL)
- Relations (for joins):
  - `link` -> `payment_links` (MANY_TO_ONE; `link_id = id`)
  - `paymentAttempts` -> `payment_attempts` (ONE_TO_MANY; `id = attempt_group_id`)

### `payment_attempts` — PAYMENTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
  - **MANDATORY:** filter `created_at` with op `between` or `gte`+`lte` pair; range <= 180 days. payment_attempts is a large history table; a bounded created_at range keeps the report query indexed.
- **INDEXED FILTER REQUIRED:** include at least one predicate on an INDEXED column.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `reference` (string; INDEXED, NOT NULL)
  - `idempotency_key` (string; INDEXED)
  - `link_id` (uuid; INDEXED, NOT NULL)
  - `attempt_group_id` (uuid; INDEXED, NOT NULL)
  - `application_id` (uuid; INDEXED, NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `rail_id` (uuid; INDEXED, NOT NULL)
  - `route_id` (uuid; INDEXED, NOT NULL)
  - `credential_set_id` (uuid; INDEXED, NOT NULL)
  - `gateway_version_id` (uuid; INDEXED, NOT NULL)
  - `commission_profile_id` (uuid; INDEXED, NOT NULL)
  - `env` (enum:GatewayEnvironmentType {SANDBOX | LIVE}; NOT NULL)
  - `mode` (string; NOT NULL)
  - `sub_mode` (string)
  - `status` (enum:AttemptStatus {CREATED | INITIATING | AWAITING_CUSTOMER | AUTHORIZING | VERIFYING | UNKNOWN | SUCCEEDED | FAILED | EXPIRED | CANCELLED | BLOCKED | PARTIALLY_REFUNDED | REFUNDED | DISPUTED}; INDEXED, NOT NULL)
  - `substatus` (string)
  - `gateway_reference` (string)
  - `provider_reference` (string)
  - `network_reference` (string)
  - `requested_amount` (decimal; NOT NULL)
  - `requested_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `surcharge_amount` (decimal; NOT NULL)
  - `surcharge_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `total_charged_amount` (decimal; NOT NULL)
  - `total_charged_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `gateway_amount_wire` (string)
  - `settled_amount` (decimal)
  - `settled_amount_minor` (bigint; minor scale 1000)
  - `gateway_fee_amount` (decimal)
  - `gateway_fee_amount_minor` (bigint; minor scale 1000)
  - `platform_commission_amount` (decimal; NOT NULL)
  - `platform_commission_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `net_merchant_amount` (decimal; NOT NULL)
  - `net_merchant_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `fee_bearer` (enum:FeeBearer {MERCHANT_ABSORBS | PAYER_SURCHARGE | SPLIT}; NOT NULL)
  - `settlement_target` (enum:SettlementTarget {PLATFORM_CLEARING | MERCHANT_DIRECT | PROVIDER_HELD}; NOT NULL)
  - `wallet_id` (uuid; INDEXED)
  - `wallet_gl_account_id` (uuid)
  - `currency` (string; NOT NULL)
  - `customer_fields_masked` (json; NOT NULL)
  - `public_outputs` (json)
  - `point_of_no_return` (boolean; NOT NULL)
  - `otp_attempts` (int; NOT NULL)
  - `last_otp_sent_at` (datetime)
  - `client_ip` (string; PII_MASKED)
  - `user_agent` (string; PII_MASKED)
  - `expires_at` (datetime; NOT NULL)
  - `grace_expires_at` (datetime; NOT NULL)
  - `next_check_at` (datetime; INDEXED)
  - `ledger_entry_id` (uuid; INDEXED)
  - `terminal_at` (datetime)
  - `first_terminal_at` (datetime; INDEXED)
  - `first_unknown_at` (datetime; INDEXED)
  - `canonical_error` (string)
- Relations (for joins):
  - `link` -> `payment_links` (MANY_TO_ONE; `link_id = id`)
  - `attemptGroup` -> `attempt_groups` (MANY_TO_ONE; `attempt_group_id = id`)
  - `application` -> `applications` (MANY_TO_ONE; `application_id = id`)
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `rail` -> `rails` (MANY_TO_ONE; `rail_id = id`)
  - `route` -> `rail_routes` (MANY_TO_ONE; `route_id = id`)
  - `gatewayVersion` -> `gateway_versions` (MANY_TO_ONE; `gateway_version_id = id`)
  - `commissionProfile` -> `commission_profiles` (MANY_TO_ONE; `commission_profile_id = id`)
  - `ledgerEntry` -> `journal_entries` (MANY_TO_ONE; `ledger_entry_id = id`)
  - `stepLogs` -> `attempt_step_logs` (ONE_TO_MANY; `id = attempt_id`)
  - `adjustments` -> `adjustments` (ONE_TO_MANY; `id = source_attempt_id`)
  - `disputes` -> `disputes` (ONE_TO_MANY; `id = attempt_id`)
  - `operatorCases` -> `operator_cases` (ONE_TO_MANY; `id = attempt_id`)
  - `inquirySchedules` -> `gateway_inquiry_schedules` (ONE_TO_MANY; `id = attempt_id`)
  - `inboundEvents` -> `inbound_events` (ONE_TO_MANY; `id = attempt_id`)
  - `reconciliationItems` -> `reconciliation_items` (ONE_TO_MANY; `id = attempt_id`)

### `attempt_step_logs` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `attempt_id` (uuid; INDEXED, NOT NULL)
  - `gateway_version_id` (uuid; INDEXED, NOT NULL)
  - `phase` (string; NOT NULL)
  - `step_id` (uuid; INDEXED)
  - `step_order` (int; NOT NULL)
  - `redacted_request_json` (json; NOT NULL)
  - `redacted_response_text` (string; NOT NULL)
  - `http_status` (int)
  - `duration_ms` (int)
  - `outcome` (string; NOT NULL)
- Relations (for joins):
  - `attempt` -> `payment_attempts` (MANY_TO_ONE; `attempt_id = id`)
  - `gatewayVersion` -> `gateway_versions` (MANY_TO_ONE; `gateway_version_id = id`)

### `inbound_events` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `channel_id` (uuid; INDEXED, NOT NULL)
  - `gateway_id` (uuid; INDEXED, NOT NULL)
  - `env` (string; NOT NULL)
  - `raw_body_bytes` (string; NOT NULL)
  - `redacted_headers_json` (json; NOT NULL)
  - `source_ip` (string; PII_MASKED, NOT NULL)
  - `verified` (boolean; NOT NULL)
  - `verification_error` (string)
  - `dedupe_key` (string; INDEXED, NOT NULL)
  - `attempt_id` (uuid; INDEXED)
  - `received_at` (datetime; INDEXED, NOT NULL)
  - `processed_at` (datetime; INDEXED)
  - `processing_result` (string)
  - `claimed_at` (datetime; INDEXED)
  - `claimed_by` (string)
- Relations (for joins):
  - `gateway` -> `gateways` (MANY_TO_ONE; `gateway_id = id`)
  - `attempt` -> `payment_attempts` (MANY_TO_ONE; `attempt_id = id`)

### `operator_cases` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `case_number` (int; INDEXED, NOT NULL)
  - `attempt_id` (uuid; INDEXED)
  - `reconciliation_item_id` (uuid; INDEXED)
  - `kind` (enum:OperatorCaseKind {UNKNOWN | HELD | CONFLICT | MISMATCH | LATE_SUCCESS | MANUAL_REVIEW | UNMATCHED_STATEMENT}; INDEXED, NOT NULL)
  - `case_type` (string; INDEXED)
  - `source` (string)
  - `domain` (string; INDEXED)
  - `confidentiality` (string; NOT NULL)
  - `title_key` (string)
  - `title_params` (json)
  - `title_text` (string)
  - `summary` (string)
  - `details_json` (json)
  - `subject_type` (string; INDEXED)
  - `subject_id` (string; INDEXED)
  - `subject_label` (string)
  - `priority` (enum:OperatorCasePriority {P1 | P2 | P3}; INDEXED, NOT NULL)
  - `sla_due_at` (datetime; INDEXED, NOT NULL)
  - `state` (enum:OperatorCaseState {OPEN | IN_PROGRESS | PENDING_CHECKER | RESOLVED}; INDEXED, NOT NULL)
  - `assignee_user_id` (uuid; INDEXED)
  - `resolution_notes` (string)
  - `resolution_code` (string)
  - `resolution_summary` (string)
  - `resolved_at` (datetime)
  - `resolved_by_user_id` (uuid; INDEXED)
  - `approval_request_id` (uuid; INDEXED)
  - `subject_key` (string)
- Relations (for joins):
  - `attempt` -> `payment_attempts` (MANY_TO_ONE; `attempt_id = id`)
  - `reconciliationItem` -> `reconciliation_items` (MANY_TO_ONE; `reconciliation_item_id = id`)
  - `assignee` -> `users` (MANY_TO_ONE; `assignee_user_id = id`)
  - `resolvedBy` -> `users` (MANY_TO_ONE; `resolved_by_user_id = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `inquirySchedules` -> `gateway_inquiry_schedules` (ONE_TO_MANY; `id = operator_case_id`)
  - `events` -> `operator_case_events` (ONE_TO_MANY; `id = case_id`)
  - `links` -> `operator_case_links` (ONE_TO_MANY; `id = case_id`)

### `operator_case_events` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `case_id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `event_type` (string; NOT NULL)
  - `actor_type` (string; NOT NULL)
  - `actor_user_id` (uuid)
  - `actor_email` (string; PII_MASKED)
  - `summary` (string; NOT NULL)
  - `details_json` (json)
- Relations (for joins):
  - `operatorCase` -> `operator_cases` (MANY_TO_ONE; `case_id = id`)

### `operator_case_links` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `case_id` (uuid; INDEXED, NOT NULL)
  - `link_type` (string; INDEXED, NOT NULL)
  - `target_id` (string; INDEXED)
  - `label_key` (string)
  - `label_text` (string)
  - `metadata` (json)
  - `created_at` (datetime; NOT NULL)
- Relations (for joins):
  - `operatorCase` -> `operator_cases` (MANY_TO_ONE; `case_id = id`)

### `gateway_inquiry_schedules` — GATEWAYS
- Access: authorities `gateway:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `attempt_id` (uuid; INDEXED, NOT NULL)
  - `operator_case_id` (uuid; INDEXED)
  - `source` (enum:GatewayInquiryScheduleSource {OPERATOR_CASE | AUTOMATIC}; INDEXED, NOT NULL)
  - `status` (enum:GatewayInquiryScheduleStatus {SCHEDULED | RUNNING | RETRYING | COMPLETED | FAILED | CANCELLED | EXPIRED}; INDEXED, NOT NULL)
  - `scheduled_by_user_id` (uuid; INDEXED)
  - `reason` (string)
  - `checklist` (json)
  - `previous_next_check_at` (datetime)
  - `window_started_at` (datetime)
  - `next_run_at` (datetime; INDEXED, NOT NULL)
  - `last_run_at` (datetime)
  - `attempts` (int; NOT NULL)
  - `last_result` (string)
  - `last_error` (string)
  - `completed_at` (datetime)
  - `cancelled_at` (datetime)
  - `cancelled_by_user_id` (uuid; INDEXED)
  - `cancel_reason` (string)
- Relations (for joins):
  - `attempt` -> `payment_attempts` (MANY_TO_ONE; `attempt_id = id`)
  - `operatorCase` -> `operator_cases` (MANY_TO_ONE; `operator_case_id = id`)
  - `scheduledBy` -> `users` (MANY_TO_ONE; `scheduled_by_user_id = id`)
  - `cancelledBy` -> `users` (MANY_TO_ONE; `cancelled_by_user_id = id`)

### `reconciliation_runs` — RECONCILIATION
- Access: authorities `reconciliation:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `statement_source_id` (uuid; INDEXED, NOT NULL)
  - `window_start` (datetime; NOT NULL)
  - `window_end` (datetime; NOT NULL)
  - `file_hash` (string; INDEXED, NOT NULL)
  - `stats_json` (json; NOT NULL)
  - `file_name` (string)
  - `storage_object_id` (uuid; INDEXED)
  - `ingested_at` (datetime; INDEXED)
  - `currency` (string; INDEXED)
  - `auto_post` (boolean)
- Relations (for joins):
  - `storageObject` -> `storage_objects` (MANY_TO_ONE; `storage_object_id = id`)
  - `statementSource` -> `statement_sources` (MANY_TO_ONE; `statement_source_id = id`)
  - `items` -> `reconciliation_items` (ONE_TO_MANY; `id = run_id`)

### `background_jobs` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `job_type` (enum:BackgroundJobType {RECONCILIATION_RUN | ADJUSTMENT_EXECUTION | REFUND_INQUIRY}; NOT NULL)
  - `reference_type` (string; INDEXED, NOT NULL)
  - `reference_id` (string; INDEXED, NOT NULL)
  - `payload_json` (json; NOT NULL)
  - `state` (enum:BackgroundJobState {QUEUED | RUNNING | SUCCEEDED | FAILED}; INDEXED, NOT NULL)
  - `attempts` (int; NOT NULL)
  - `max_attempts` (int; NOT NULL)
  - `available_at` (datetime; INDEXED, NOT NULL)
  - `locked_at` (datetime; INDEXED)
  - `last_error` (string)
  - `completed_at` (datetime)
- Relations: none

### `reconciliation_items` — RECONCILIATION
- Access: authorities `reconciliation:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `run_id` (uuid; INDEXED, NOT NULL)
  - `attempt_id` (uuid; INDEXED)
  - `our_reference` (string; NOT NULL)
  - `provider_reference` (string; NOT NULL)
  - `batch_reference` (string)
  - `statement_amount` (decimal; NOT NULL)
  - `statement_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `statement_fee` (decimal; NOT NULL)
  - `statement_fee_minor` (bigint; minor scale 1000, NOT NULL)
  - `result` (enum:ReconciliationResult {MATCHED | AMOUNT_MISMATCH | MISSING_AT_GATEWAY | MISSING_LOCALLY | DUPLICATE}; INDEXED, NOT NULL)
  - `operator_case_id` (string)
  - `row_type` (string)
  - `currency` (string; INDEXED)
  - `gateway_id` (uuid; INDEXED)
  - `env` (string)
  - `credential_set_id` (uuid)
- Relations (for joins):
  - `run` -> `reconciliation_runs` (MANY_TO_ONE; `run_id = id`)
  - `attempt` -> `payment_attempts` (MANY_TO_ONE; `attempt_id = id`)
  - `operatorCase` -> `operator_cases` (ONE_TO_ONE; `id = reconciliation_item_id`)

### `gateway_health_samples` — GATEWAYS
- Access: authorities `gateway:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `route_id` (uuid; INDEXED, NOT NULL)
  - `window_start` (datetime; INDEXED, NOT NULL)
  - `definitive_failures` (int; NOT NULL)
  - `ambiguous_unknowns` (int; NOT NULL)
  - `rate_limits_429` (int; NOT NULL)
  - `ignored_outcomes` (int; NOT NULL)
  - `successes` (int; NOT NULL)
  - `p50_ms` (int)
  - `p95_ms` (int)
  - `p99_ms` (int)
- Relations (for joins):
  - `route` -> `rail_routes` (MANY_TO_ONE; `route_id = id`)

### `route_health_events` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `route_id` (uuid; INDEXED, NOT NULL)
  - `from_state` (enum:HealthState {HEALTHY | DEGRADED | OPEN_BREAKER})
  - `to_state` (enum:HealthState {HEALTHY | DEGRADED | OPEN_BREAKER}; NOT NULL)
  - `source` (enum:RouteHealthEventSource {TRAFFIC | PROBE | CREDENTIAL | OVERRIDE | EXPIRY | SHADOW | INITIAL | MIGRATION}; NOT NULL)
  - `reason` (string)
  - `evidence_json` (json)
  - `actor_user_id` (uuid)
  - `approval_request_id` (uuid)
- Relations (for joins):
  - `route` -> `rail_routes` (MANY_TO_ONE; `route_id = id`)

### `route_health_probes` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `route_id` (uuid; INDEXED, NOT NULL)
  - `credential_set_id` (uuid)
  - `gateway_version_id` (uuid)
  - `method` (enum:RouteHealthProbeMethod {CREDENTIAL_CHECK | BASE_URL | NONE}; NOT NULL)
  - `status` (enum:RouteHealthProbeStatus {PASSED | FAILED | SKIPPED}; NOT NULL)
  - `reason` (string)
  - `http_status` (int)
  - `latency_ms` (int)
- Relations (for joins):
  - `route` -> `rail_routes` (MANY_TO_ONE; `route_id = id`)

### `detail_change_logs` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `actor_id` (uuid; INDEXED, NOT NULL)
  - `merchant_id` (uuid; INDEXED)
  - `entity_type` (string; INDEXED, NOT NULL)
  - `entity_id` (string; INDEXED, NOT NULL)
  - `field_name` (string; NOT NULL)
  - `old_value` (string)
  - `new_value` (string)
  - `approval_request_id` (uuid; INDEXED)
  - `source` (enum:DetailChangeSource {PORTAL | ADMIN | API | SYSTEM}; NOT NULL)
  - `request_id` (string; NOT NULL)
  - `client_ip` (string; PII_MASKED)
- Relations (for joins):
  - `actor` -> `users` (MANY_TO_ONE; `actor_id = id`)
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)

### `audit_log` — SECURITY_AUDIT
- Access: authorities `security:read`
- Merchant scopable: no (back-office only).
  - **MANDATORY:** filter `created_at` with op `between` or `gte`+`lte` pair; range <= 180 days. audit_log is a large append-only security table.
- **INDEXED FILTER REQUIRED:** include at least one predicate on an INDEXED column.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `actor_id` (uuid; INDEXED, NOT NULL)
  - `role` (string; NOT NULL)
  - `action` (string; NOT NULL)
  - `entity_type` (string; INDEXED, NOT NULL)
  - `entity_id` (string; INDEXED, NOT NULL)
  - `before_json` (json; PII_MASKED, NOT NULL)
  - `after_json` (json; PII_MASKED, NOT NULL)
  - `approval_request_id` (uuid; INDEXED)
- Relations (for joins):
  - `actor` -> `users` (MANY_TO_ONE; `actor_id = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)

### `audit_chain_anchors` — SECURITY_AUDIT
- Access: authorities `security:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `last_seq_no` (bigint; INDEXED, NOT NULL)
  - `last_row_hash` (string; NOT NULL)
  - `rows_verified_total` (bigint; NOT NULL)
  - `rows_verified_this_run` (int; NOT NULL)
  - `key_id` (string; NOT NULL)
  - `signature` (string; NOT NULL)
- Relations: none

### `join_requests` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `submitted_by_user_id` (uuid; INDEXED, NOT NULL)
  - `status` (enum:JoinRequestStatus {DRAFT | SUBMITTED | IN_REVIEW | INFO_REQUESTED | PENDING_CHECKER | APPROVED | REJECTED | WITHDRAWN | EXPIRED}; INDEXED, NOT NULL)
  - `onboarding_channel` (enum:OnboardingChannel {SELF_SERVICE | ADMIN_ASSISTED}; NOT NULL)
  - `submitted_at` (datetime)
  - `assigned_reviewer_id` (uuid; INDEXED)
  - `sla_due_at` (datetime; INDEXED, NOT NULL)
  - `screening_id` (uuid; INDEXED)
  - `proposed_risk_tier` (enum:RiskTier {LOW | STANDARD | HIGH}; INDEXED, NOT NULL)
  - `four_eyes_required` (boolean; NOT NULL)
  - `four_eyes_reasons` (json; PII_MASKED)
  - `decision` (string)
  - `decision_reason_code` (string)
  - `decision_notes` (string)
  - `info_request_json` (json; PII_MASKED)
  - `profile_json` (json; PII_MASKED)
  - `review_checklist_json` (json; PII_MASKED)
  - `duplicate_flags_json` (json; PII_MASKED)
  - `sla_paused_at` (datetime)
  - `sla_remaining_seconds` (int)
  - `last_screened_at` (datetime)
  - `resubmission_of_id` (uuid; INDEXED)
  - `approval_request_id` (uuid; INDEXED)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `submittedBy` -> `users` (MANY_TO_ONE; `submitted_by_user_id = id`)
  - `assignedReviewer` -> `users` (MANY_TO_ONE; `assigned_reviewer_id = id`)
  - `screening` -> `aml_screenings` (MANY_TO_ONE; `screening_id = id`)
  - `resubmissionOf` -> `join_requests` (MANY_TO_ONE; `resubmission_of_id = id`)
  - `resubmissions` -> `join_requests` (ONE_TO_MANY; `id = resubmission_of_id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `kybDocuments` -> `kyb_documents` (ONE_TO_MANY; `id = join_request_id`)
  - `kybRevalidationRequests` -> `kyb_revalidation_requests` (ONE_TO_MANY; `id = join_request_id`)

### `kyb_documents` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `join_request_id` (uuid; INDEXED)
  - `subject_type` (enum:KybSubjectType {MERCHANT | BENEFICIAL_OWNER}; NOT NULL)
  - `subject_id` (string; NOT NULL)
  - `doc_type` (enum:KybDocumentType {COMMERCIAL_REGISTRY | TAX_CERTIFICATE | ARTICLES_OF_ASSOCIATION | OWNER_ID | SIGNATORY_ID | PROOF_OF_ADDRESS | BANK_LETTER | SECTOR_LICENSE | OTHER}; INDEXED, NOT NULL)
  - `storage_key` (string; NOT NULL)
  - `original_file_name` (string; PII_MASKED)
  - `storage_object_id` (uuid; INDEXED)
  - `sha256` (string; INDEXED, NOT NULL)
  - `mime` (string; NOT NULL)
  - `size_bytes` (int; NOT NULL)
  - `av_status` (enum:AvStatus {PENDING | CLEAN | INFECTED}; INDEXED, NOT NULL)
  - `status` (enum:KybDocumentStatus {UPLOADED | ACCEPTED | REJECTED | EXPIRED}; INDEXED, NOT NULL)
  - `uploaded_by` (uuid; INDEXED)
  - `reviewed_by` (uuid; INDEXED)
  - `reviewed_at` (datetime)
  - `expires_on` (datetime; INDEXED)
  - `rejection_reason_code` (string)
  - `review_notes` (string)
  - `duplicate_justification` (string)
  - `status_changed_at` (datetime)
  - `expiry_notice_30_sent_at` (datetime)
  - `expiry_notice_7_sent_at` (datetime)
  - `expired_at` (datetime)
  - `av_scanned_at` (datetime)
  - `av_engine` (string)
  - `av_signature` (string)
  - `av_scan_attempts` (int; NOT NULL)
  - `av_next_scan_at` (datetime)
  - `av_last_error` (string)
- Relations (for joins):
  - `storageObject` -> `storage_objects` (MANY_TO_ONE; `storage_object_id = id`)
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `joinRequest` -> `join_requests` (MANY_TO_ONE; `join_request_id = id`)
  - `uploadedBy` -> `users` (MANY_TO_ONE; `uploaded_by = id`)
  - `reviewedBy` -> `users` (MANY_TO_ONE; `reviewed_by = id`)
  - `revalidationSourceRequests` -> `kyb_revalidation_requests` (ONE_TO_MANY; `id = document_id`)
  - `fulfilledRevalidationRequests` -> `kyb_revalidation_requests` (ONE_TO_MANY; `id = fulfilled_document_id`)

### `kyb_revalidation_requests` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `join_request_id` (uuid; INDEXED)
  - `document_id` (uuid; INDEXED)
  - `doc_type` (enum:KybDocumentType {COMMERCIAL_REGISTRY | TAX_CERTIFICATE | ARTICLES_OF_ASSOCIATION | OWNER_ID | SIGNATORY_ID | PROOF_OF_ADDRESS | BANK_LETTER | SECTOR_LICENSE | OTHER}; NOT NULL)
  - `reason_code` (string; NOT NULL)
  - `message` (string; NOT NULL)
  - `status` (enum:KybRevalidationStatus {OPEN | FULFILLED | CANCELLED | EXPIRED}; INDEXED, NOT NULL)
  - `requested_by` (uuid; INDEXED, NOT NULL)
  - `requested_at` (datetime; NOT NULL)
  - `due_at` (datetime; INDEXED)
  - `fulfilled_at` (datetime)
  - `fulfilled_document_id` (uuid; INDEXED)
  - `resolution_notes` (string)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `joinRequest` -> `join_requests` (MANY_TO_ONE; `join_request_id = id`)
  - `sourceDocument` -> `kyb_documents` (MANY_TO_ONE; `document_id = id`)
  - `fulfilledDocument` -> `kyb_documents` (MANY_TO_ONE; `fulfilled_document_id = id`)
  - `requestedBy` -> `users` (MANY_TO_ONE; `requested_by = id`)

### `beneficial_owners` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `full_name_ar` (string; PII_MASKED, NOT NULL)
  - `full_name_en` (string; PII_MASKED)
  - `date_of_birth` (datetime; PII_MASKED, NOT NULL)
  - `nationality` (string; PII_MASKED, NOT NULL)
  - `ownership_percent` (decimal)
  - `role` (enum:BeneficialOwnerRole {OWNER | DIRECTOR | SIGNATORY | CONTROLLER}; NOT NULL)
  - `pep_declared` (boolean; NOT NULL)
  - `screening_status` (enum:ScreeningStatus {NOT_SCREENED | CLEAR | POTENTIAL_MATCH | CONFIRMED_MATCH}; INDEXED, NOT NULL)
  - `active` (boolean; NOT NULL)
  - `valid_from` (datetime; NOT NULL)
  - `valid_to` (datetime)
- Relations (for joins):
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)

### `aml_screenings` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `subject_type` (enum:AmlScreeningSubjectType {MERCHANT | BENEFICIAL_OWNER | END_CLIENT | PAYMENT_ATTEMPT}; INDEXED, NOT NULL)
  - `subject_id` (string; INDEXED, NOT NULL)
  - `trigger` (enum:AmlScreeningTrigger {ONBOARDING | PERIODIC | LIST_UPDATE | OWNER_CHANGE | TRANSACTION | MANUAL}; NOT NULL)
  - `provider_code` (string; INDEXED, NOT NULL)
  - `provider_request_ref` (string)
  - `list_versions_json` (json; NOT NULL)
  - `result` (enum:AmlScreeningResult {CLEAR | POTENTIAL_MATCH | CONFIRMED_MATCH | ERROR}; INDEXED, NOT NULL)
  - `match_count` (int; NOT NULL)
  - `highest_score` (decimal)
  - `requested_at` (datetime; INDEXED, NOT NULL)
  - `completed_at` (datetime)
- Relations (for joins):
  - `matches` -> `aml_screening_matches` (ONE_TO_MANY; `id = screening_id`)
  - `amlCases` -> `aml_cases` (ONE_TO_MANY; `id = screening_id`)
  - `joinRequests` -> `join_requests` (ONE_TO_MANY; `id = screening_id`)

### `aml_screening_matches` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `screening_id` (uuid; INDEXED, NOT NULL)
  - `list_type` (enum:AmlMatchListType {SANCTIONS | PEP | ADVERSE_MEDIA | INTERNAL_WATCHLIST}; NOT NULL)
  - `list_name` (string; NOT NULL)
  - `list_entry_ref` (string; NOT NULL)
  - `matched_name` (string; PII_MASKED, NOT NULL)
  - `score` (decimal; NOT NULL)
  - `attributes_json` (json; PII_MASKED, NOT NULL)
  - `disposition` (enum:AmlMatchDisposition {UNREVIEWED | FALSE_POSITIVE | TRUE_MATCH | ESCALATED}; NOT NULL)
  - `disposition_by` (uuid; INDEXED)
  - `disposition_notes` (string)
  - `suppress_future` (boolean; NOT NULL)
  - `suppress_until` (datetime)
- Relations (for joins):
  - `screening` -> `aml_screenings` (MANY_TO_ONE; `screening_id = id`)
  - `dispositionBy` -> `users` (MANY_TO_ONE; `disposition_by = id`)

### `aml_rules` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `code` (string; INDEXED, NOT NULL)
  - `name` (string; NOT NULL)
  - `rule_type` (enum:AmlRuleType {SINGLE_AMOUNT | CUMULATIVE_WINDOW | STRUCTURING | RISK_TIER | COUNTERPARTY_COUNTRY | RAIL | MERCHANT_DIRECT_AMOUNT}; INDEXED, NOT NULL)
  - `scope` (json; NOT NULL)
  - `params` (json; NOT NULL)
  - `action` (enum:AmlRuleAction {HOLD | FLAG | BLOCK | CASE_ONLY}; NOT NULL)
  - `base_severity` (enum:AmlBaseSeverity {LOW | MEDIUM | HIGH | CRITICAL}; NOT NULL)
  - `active` (boolean; INDEXED, NOT NULL)
  - `version` (int; NOT NULL)
  - `effective_from` (datetime; NOT NULL)
  - `effective_to` (datetime)
  - `approval_request_id` (uuid; INDEXED)
- Relations (for joins):
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `amlCases` -> `aml_cases` (ONE_TO_MANY; `id = rule_id`)

### `reporting_rules` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `authority` (string; NOT NULL)
  - `report_type` (enum:ReportingType {LARGE_TRANSACTION | SUSPICIOUS_ACTIVITY | PERIODIC_RETURN | INCIDENT}; NOT NULL)
  - `threshold_amount` (decimal)
  - `threshold_amount_minor` (bigint; minor scale 1000)
  - `window_seconds` (int)
  - `currency` (string; NOT NULL)
  - `conditions` (json; NOT NULL)
  - `source_reference` (string)
  - `status` (enum:ReportingRuleStatus {PROVISIONAL | CONFIRMED}; INDEXED, NOT NULL)
  - `effective_from` (datetime; NOT NULL)
  - `effective_to` (datetime)
  - `approval_request_id` (uuid; INDEXED)
  - `primary_output_format` (enum:ReportOutputFormat {XML | XLSX | DOCX})
- Relations (for joins):
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)

### `regulatory_reports` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `report_type` (enum:ReportingType {LARGE_TRANSACTION | SUSPICIOUS_ACTIVITY | PERIODIC_RETURN | INCIDENT}; INDEXED, NOT NULL)
  - `authority` (string; NOT NULL)
  - `subject_type` (string; NOT NULL)
  - `subject_id` (string; NOT NULL)
  - `aml_case_id` (uuid; INDEXED)
  - `period_start` (datetime)
  - `period_end` (datetime)
  - `status` (enum:RegulatoryReportStatus {DRAFT | PENDING_CHECKER | APPROVED | SUBMITTED | ACKNOWLEDGED | REJECTED_BY_AUTHORITY}; INDEXED, NOT NULL)
  - `payload_sha256` (string; NOT NULL)
  - `submission_ref` (string)
  - `submitted_at` (datetime)
  - `confidential` (boolean; NOT NULL)
  - `approval_request_id` (uuid; INDEXED)
  - `due_at` (datetime; INDEXED)
  - `report_code` (string)
  - `period_key` (string)
  - `filing_channel` (string)
  - `acknowledged_at` (datetime)
  - `rejection_reason` (string)
  - `supersedes_id` (uuid)
- Relations (for joins):
  - `amlCase` -> `aml_cases` (MANY_TO_ONE; `aml_case_id = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `outputs` -> `regulatory_report_outputs` (ONE_TO_MANY; `id = report_id`)
  - `externalSubmissions` -> `external_submissions` (ONE_TO_MANY; `id = report_id`)

### `regulatory_report_schemas` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `authority` (string; INDEXED, NOT NULL)
  - `report_type` (enum:ReportingType {LARGE_TRANSACTION | SUSPICIOUS_ACTIVITY | PERIODIC_RETURN | INCIDENT}; INDEXED, NOT NULL)
  - `report_code` (string; NOT NULL)
  - `format` (enum:ReportOutputFormat {XML | XLSX | DOCX}; INDEXED, NOT NULL)
  - `schema_code` (string; INDEXED, NOT NULL)
  - `name` (string; NOT NULL)
  - `version` (int; INDEXED, NOT NULL)
  - `revision` (int; NOT NULL)
  - `cloned_from_schema_id` (uuid)
  - `status` (enum:RegulatorySchemaStatus {DRAFT | PROVISIONAL | PENDING_APPROVAL | CONFIRMED | SUPERSEDED | ARCHIVED}; INDEXED, NOT NULL)
  - `definition_text` (string)
  - `definition_sha256` (string)
  - `mapping_sha256` (string)
  - `compiled_from_sha256` (string)
  - `template_object_id` (uuid; INDEXED)
  - `template_sha256` (string)
  - `template_binding_json` (json)
  - `compiled_definition_json` (json; NOT NULL)
  - `mapping_blueprint_json` (json; NOT NULL)
  - `sample_context_json` (json)
  - `notes` (string)
  - `created_by_user_id` (uuid)
  - `approved_by_user_id` (uuid)
  - `approved_at` (datetime)
  - `approval_request_id` (uuid; INDEXED)
  - `seed_key` (string; INDEXED)
- Relations (for joins):
  - `templateObject` -> `storage_objects` (MANY_TO_ONE; `template_object_id = id`)
  - `approvalRequest` -> `approval_requests` (MANY_TO_ONE; `approval_request_id = id`)
  - `reportOutputs` -> `regulatory_report_outputs` (ONE_TO_MANY; `id = schema_id`)

### `regulatory_report_outputs` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `report_id` (uuid; INDEXED, NOT NULL)
  - `format` (enum:ReportOutputFormat {XML | XLSX | DOCX}; INDEXED, NOT NULL)
  - `revision` (int; INDEXED, NOT NULL)
  - `schema_id` (uuid; INDEXED)
  - `schema_version` (int)
  - `storage_object_id` (uuid; INDEXED)
  - `content_sha256` (string; NOT NULL)
  - `payload_sha256` (string)
  - `validation_status` (enum:ReportOutputValidationStatus {NOT_GENERATED | PROVISIONAL_SCHEMA | VALIDATED | INVALID}; NOT NULL)
  - `validation_errors_json` (json)
  - `generated_at` (datetime)
  - `generated_by_user_id` (uuid)
  - `superseded_at` (datetime; INDEXED)
  - `submitted_at` (datetime)
- Relations (for joins):
  - `storageObject` -> `storage_objects` (MANY_TO_ONE; `storage_object_id = id`)
  - `report` -> `regulatory_reports` (MANY_TO_ONE; `report_id = id`)
  - `schema` -> `regulatory_report_schemas` (MANY_TO_ONE; `schema_id = id`)

### `incidents` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `reference` (string; INDEXED, NOT NULL)
  - `title` (string; NOT NULL)
  - `summary` (string)
  - `category` (enum:IncidentCategory {AVAILABILITY | DATA_INTEGRITY | SECURITY | FRAUD | COMPLIANCE | THIRD_PARTY | PAYMENT_PROCESSING | OTHER}; INDEXED, NOT NULL)
  - `severity` (enum:IncidentSeverity {SEV1 | SEV2 | SEV3 | SEV4}; INDEXED, NOT NULL)
  - `status` (enum:IncidentStatus {DETECTED | TRIAGED | DECLARED | CONTAINED | MONITORING | RESOLVED | POSTMORTEM | CLOSED}; INDEXED, NOT NULL)
  - `impact_scope` (enum:IncidentImpactScope {PLATFORM | MERCHANT | CHECKOUT | ADMIN | MULTI_TENANT}; NOT NULL)
  - `detected_at` (datetime; INDEXED, NOT NULL)
  - `declared_at` (datetime)
  - `contained_at` (datetime)
  - `resolved_at` (datetime)
  - `closed_at` (datetime)
  - `commander_user_id` (uuid)
  - `reporter_user_id` (uuid)
  - `regulators_notified` (boolean; NOT NULL)
  - `regulatory_report_id` (uuid)
  - `postmortem_required` (boolean; NOT NULL)
  - `postmortem_due_at` (datetime)
  - `root_cause` (string)
  - `postmortem_summary` (string)
  - `postmortem_json` (json)
  - `closed_by_user_id` (uuid)
- Relations (for joins):
  - `timeline` -> `incident_timeline_entries` (ONE_TO_MANY; `id = incident_id`)
  - `responders` -> `incident_responders` (ONE_TO_MANY; `id = incident_id`)
  - `actions` -> `incident_action_items` (ONE_TO_MANY; `id = incident_id`)
  - `links` -> `incident_links` (ONE_TO_MANY; `id = incident_id`)
  - `communications` -> `incident_communications` (ONE_TO_MANY; `id = incident_id`)

### `incident_timeline_entries` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `incident_id` (uuid; INDEXED, NOT NULL)
  - `occurred_at` (datetime; INDEXED, NOT NULL)
  - `type` (enum:IncidentTimelineType {DETECTED | DECLARED | STATUS_CHANGE | NOTE | ESCALATION | COMMUNICATION | ACTION | REGULATORY}; NOT NULL)
  - `actor_user_id` (uuid)
  - `actor_name` (string)
  - `summary` (string; NOT NULL)
  - `detail_json` (json)
- Relations (for joins):
  - `incident` -> `incidents` (MANY_TO_ONE; `incident_id = id`)

### `incident_responders` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `incident_id` (uuid; INDEXED, NOT NULL)
  - `user_id` (uuid)
  - `name` (string; NOT NULL)
  - `role` (string; NOT NULL)
  - `is_commander` (boolean; NOT NULL)
  - `paged_at` (datetime)
  - `acknowledged_at` (datetime)
  - `released_at` (datetime; INDEXED)
- Relations (for joins):
  - `incident` -> `incidents` (MANY_TO_ONE; `incident_id = id`)

### `incident_action_items` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `incident_id` (uuid; INDEXED, NOT NULL)
  - `title` (string; NOT NULL)
  - `owner_user_id` (uuid; INDEXED)
  - `priority` (int; NOT NULL)
  - `status` (enum:IncidentActionStatus {OPEN | IN_PROGRESS | BLOCKED | DONE | CANCELLED}; INDEXED, NOT NULL)
  - `due_at` (datetime; INDEXED)
  - `completed_at` (datetime)
  - `notes` (string)
- Relations (for joins):
  - `incident` -> `incidents` (MANY_TO_ONE; `incident_id = id`)

### `incident_links` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `incident_id` (uuid; INDEXED, NOT NULL)
  - `link_type` (enum:IncidentLinkType {ATTEMPT | MERCHANT | RAIL | GATEWAY | REPORT | CASE | OTHER}; INDEXED, NOT NULL)
  - `target_id` (string; NOT NULL)
  - `label` (string)
- Relations (for joins):
  - `incident` -> `incidents` (MANY_TO_ONE; `incident_id = id`)

### `incident_communications` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `incident_id` (uuid; INDEXED, NOT NULL)
  - `channel` (enum:IncidentCommunicationChannel {STATUS_PAGE | EMAIL | SMS | REGULATOR | INTERNAL}; NOT NULL)
  - `audience` (string; NOT NULL)
  - `subject` (string; NOT NULL)
  - `body` (string; NOT NULL)
  - `sent_at` (datetime)
  - `sent_by_user_id` (uuid)
  - `external_ref` (string)
- Relations (for joins):
  - `incident` -> `incidents` (MANY_TO_ONE; `incident_id = id`)

### `external_filing_adapters` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `name` (string; INDEXED, NOT NULL)
  - `authority` (string; INDEXED, NOT NULL)
  - `kind` (enum:FilingAdapterKind {MANUAL | HTTP}; NOT NULL)
  - `status` (enum:FilingAdapterStatus {ACTIVE | DISABLED}; INDEXED, NOT NULL)
  - `endpoint_url` (string)
  - `auth_header_name` (string)
  - `timeout_seconds` (int; NOT NULL)
  - `config_json` (json)
  - `created_by_user_id` (uuid)
  - `last_used_at` (datetime)
- Relations (for joins):
  - `submissions` -> `external_submissions` (ONE_TO_MANY; `id = adapter_id`)

### `external_submissions` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `report_id` (uuid; INDEXED, NOT NULL)
  - `adapter_id` (uuid; INDEXED, NOT NULL)
  - `status` (enum:ExternalSubmissionStatus {PENDING | SUBMITTED | FAILED | ACKNOWLEDGED | REJECTED}; INDEXED, NOT NULL)
  - `request_sha256` (string; NOT NULL)
  - `external_ref` (string)
  - `response_code` (int)
  - `response_body` (string)
  - `submitted_at` (datetime)
  - `error_message` (string)
- Relations (for joins):
  - `report` -> `regulatory_reports` (MANY_TO_ONE; `report_id = id`)
  - `adapter` -> `external_filing_adapters` (MANY_TO_ONE; `adapter_id = id`)

### `disputes` — PAYMENTS
- Access: authorities `merchant:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `attempt_id` (uuid; INDEXED, NOT NULL)
  - `gateway_id` (uuid; INDEXED, NOT NULL)
  - `rail_id` (uuid; INDEXED, NOT NULL)
  - `external_dispute_ref` (string; INDEXED, NOT NULL)
  - `source` (enum:DisputeSource {WEBHOOK | STATEMENT | MANUAL}; NOT NULL)
  - `reason_code` (string)
  - `amount` (decimal; NOT NULL)
  - `amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `currency` (string; NOT NULL)
  - `status` (enum:DisputeStatus {OPENED | EVIDENCE_REQUESTED | EVIDENCE_SUBMITTED | WON | LOST | EXPIRED | WITHDRAWN}; INDEXED, NOT NULL)
  - `opened_at` (datetime; INDEXED, NOT NULL)
  - `evidence_due_at` (datetime; INDEXED)
  - `outcome_at` (datetime)
  - `adjustment_id` (string)
  - `evidence_json` (json)
- Relations (for joins):
  - `attempt` -> `payment_attempts` (MANY_TO_ONE; `attempt_id = id`)
  - `gateway` -> `gateways` (MANY_TO_ONE; `gateway_id = id`)
  - `rail` -> `rails` (MANY_TO_ONE; `rail_id = id`)
  - `adjustment` -> `adjustments` (ONE_TO_ONE; `id = dispute_id`)
  - `attachments` -> `dispute_attachments` (ONE_TO_MANY; `id = dispute_id`)

### `notifications` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `event_id` (string; INDEXED, NOT NULL)
  - `recipient_user_id` (uuid; INDEXED)
  - `recipient_merchant_id` (uuid; INDEXED)
  - `address_masked` (string; NOT NULL)
  - `template_code` (string; NOT NULL)
  - `channel` (enum:NotificationChannel {SMS | EMAIL | IN_APP}; NOT NULL)
  - `lang` (enum:NotificationLang {AR | EN}; NOT NULL)
  - `payload_json` (json; PII_MASKED, NOT NULL)
  - `status` (enum:NotificationStatus {QUEUED | SENT | DELIVERED | FAILED | SUPPRESSED}; INDEXED, NOT NULL)
  - `provider_message_id` (string)
  - `attempts` (int; NOT NULL)
  - `next_attempt_at` (datetime; INDEXED)
  - `last_error` (string)
  - `sent_at` (datetime)
  - `delivered_at` (datetime)
- Relations (for joins):
  - `recipientUser` -> `users` (MANY_TO_ONE; `recipient_user_id = id`)
  - `recipientMerchant` -> `merchants` (MANY_TO_ONE; `recipient_merchant_id = id`)

### `platform_setting_secrets` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `key` (string; INDEXED, NOT NULL)
  - `scope` (string; INDEXED, NOT NULL)
  - `version` (int; INDEXED, NOT NULL)
  - `field` (string; INDEXED, NOT NULL)
- Relations: none

### `communication_channel_status` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `channel` (string; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `last_test_at` (datetime)
  - `last_test_status` (string)
  - `last_test_error` (string)
  - `last_delivery_at` (datetime)
  - `last_delivery_status` (string)
  - `last_delivery_error` (string)
  - `consecutive_failures` (int; NOT NULL)
  - `last_alert_at` (datetime)
- Relations: none

### `oauth_states` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `mode` (string; NOT NULL)
  - `return_path` (string; NOT NULL)
  - `redirect_uri` (string; NOT NULL)
  - `nonce` (string; NOT NULL)
  - `ip` (string; PII_MASKED)
  - `expires_at` (datetime; INDEXED, NOT NULL)
  - `consumed_at` (datetime)
- Relations: none

### `oauth_login_tickets` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `created_at` (datetime; NOT NULL)
  - `user_id` (uuid; INDEXED, NOT NULL)
  - `expires_at` (datetime; INDEXED, NOT NULL)
  - `consumed_at` (datetime)
- Relations (for joins):
  - `user` -> `users` (MANY_TO_ONE; `user_id = id`)

### `gl_account_shards` — LEDGER
- Access: authorities `finance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `gl_account_id` (uuid; INDEXED, NOT NULL)
  - `shard_id` (int; NOT NULL)
  - `current_balance` (decimal; NOT NULL)
  - `current_balance_minor` (bigint; minor scale 1000, NOT NULL)
  - `line_seq` (bigint; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
  - `shard_no` (int; INDEXED, NOT NULL)
  - `balance_minor` (bigint; minor scale 1000, NOT NULL)
- Relations (for joins):
  - `glAccount` -> `gl_accounts` (MANY_TO_ONE; `gl_account_id = id`)

### `rm_merchant_daily_stats` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `merchant_id` (uuid; NOT NULL)
  - `day` (datetime; INDEXED, NOT NULL)
  - `currency` (string; NOT NULL)
  - `attempt_count` (int; NOT NULL)
  - `success_count` (int; NOT NULL)
  - `failure_count` (int; NOT NULL)
  - `gross_amount` (decimal; NOT NULL)
  - `gross_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `net_amount` (decimal; NOT NULL)
  - `net_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `success_amount` (decimal; NOT NULL)
  - `success_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `success_net_amount` (decimal; NOT NULL)
  - `success_net_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
- Relations: none

### `rm_route_daily_volumes` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `route_id` (uuid; NOT NULL)
  - `day` (datetime; INDEXED, NOT NULL)
  - `currency` (string; NOT NULL)
  - `attempt_count` (int; NOT NULL)
  - `success_count` (int; NOT NULL)
  - `volume_amount` (decimal; NOT NULL)
  - `volume_amount_minor` (bigint; minor scale 1000, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
- Relations: none

### `merchant_report_chrome_specs` — MERCHANTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `code` (string; INDEXED, NOT NULL)
  - `version` (int; INDEXED, NOT NULL)
  - `name` (string; NOT NULL)
  - `chrome_type` (enum:ReportChromeType {HEADER | FOOTER}; INDEXED, NOT NULL)
  - `status` (enum:ReportSpecStatus {DRAFT | VERIFIED | PUBLISHED | ARCHIVED}; INDEXED, NOT NULL)
  - `is_default_for_merchant` (boolean; INDEXED, NOT NULL)
  - `default_revoked_at` (datetime)
  - `default_revoked_reason` (string)
  - `engine_version` (string; NOT NULL)
  - `spec_schema_version` (string; NOT NULL)
  - `authoring_transcript_version` (string)
  - `spec_json` (json; NOT NULL)
  - `spec_sha256` (string; NOT NULL)
  - `asset_bundle_id` (uuid; INDEXED)
  - `created_by_user_id` (uuid; NOT NULL)
  - `published_by_user_id` (uuid)
  - `published_at` (datetime)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
- Relations: none

### `storage_objects` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `bucket` (enum:StorageBucketTier {HOT | COLD | QUARANTINE}; INDEXED, NOT NULL)
  - `namespace` (enum:StorageNamespace {KYB_DOCUMENTS | RECON_STATEMENTS | REGULATORY_REPORTS | REPORT_STUDIO_ASSETS | MERCHANT_STATEMENTS | DISPUTE_EVIDENCE | AML_CASE_ATTACHMENTS | SYSTEM_BRAND_ASSETS | BACKUP_ARTIFACTS}; INDEXED, NOT NULL)
  - `storage_key` (string; INDEXED, NOT NULL)
  - `status` (enum:StorageObjectStatus {STAGING | QUARANTINE_PENDING_AV | QUARANTINE_REJECTED | ACTIVE | PURGED}; INDEXED, NOT NULL)
  - `sha256_hex` (string; INDEXED, NOT NULL)
  - `byte_size` (bigint; NOT NULL)
  - `chunk_size_bytes` (int; NOT NULL)
  - `chunk_count` (int; NOT NULL)
  - `detected_mime_type` (string; NOT NULL)
  - `original_filename` (string)
  - `kek_key_version` (int; INDEXED, NOT NULL)
  - `wrapped_dek` (string; NOT NULL)
  - `dek_nonce` (string; NOT NULL)
  - `stream_nonce_prefix` (string; NOT NULL)
  - `owner_merchant_id` (uuid; INDEXED)
  - `uploaded_by_actor_type` (string; NOT NULL)
  - `uploaded_by_actor_id` (string; NOT NULL)
  - `required_authority` (string; NOT NULL)
  - `confidentiality_tier` (string; NOT NULL)
  - `retain_until` (datetime)
  - `legal_hold` (boolean; INDEXED, NOT NULL)
  - `legal_hold_reason` (string)
  - `legal_hold_by_admin_id` (uuid)
  - `legal_hold_placed_at` (datetime)
  - `gc_eligible_at` (datetime; INDEXED)
  - `gc_claimed_at` (datetime)
  - `av_scan_status` (enum:StorageAvScanStatus {NOT_REQUIRED | PENDING | CLEAN | INFECTED | SCAN_ERROR}; NOT NULL)
  - `av_scanned_at` (datetime)
  - `av_signature` (string)
  - `last_scrubbed_at` (datetime; INDEXED)
  - `scrub_error_count` (int; NOT NULL)
  - `metadata` (json)
  - `staging_expires_at` (datetime; INDEXED, NOT NULL)
  - `activated_at` (datetime)
  - `purged_at` (datetime)
  - `created_at` (datetime; INDEXED, NOT NULL)
  - `updated_at` (datetime; NOT NULL)
- Relations (for joins):
  - `locks` -> `storage_object_locks` (ONE_TO_MANY; `id = object_id`)
  - `accessLogs` -> `storage_object_access_logs` (ONE_TO_MANY; `id = object_id`)
  - `kybDocuments` -> `kyb_documents` (ONE_TO_MANY; `id = storage_object_id`)
  - `reconRuns` -> `reconciliation_runs` (ONE_TO_MANY; `id = storage_object_id`)
  - `regReportSchemas` -> `regulatory_report_schemas` (ONE_TO_MANY; `id = template_object_id`)
  - `regReportOutputs` -> `regulatory_report_outputs` (ONE_TO_MANY; `id = storage_object_id`)
  - `reportAssetBundleEntries` -> `report_asset_bundle_entries` (ONE_TO_MANY; `id = storage_object_id`)
  - `disputeAttachments` -> `dispute_attachments` (ONE_TO_MANY; `id = storage_object_id`)
  - `amlCaseEvidences` -> `aml_case_evidence` (ONE_TO_MANY; `id = storage_object_id`)

### `storage_object_locks` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `object_id` (uuid; INDEXED, NOT NULL)
  - `holder_type` (string; INDEXED, NOT NULL)
  - `holder_id` (string; INDEXED, NOT NULL)
  - `retention_floor_until` (datetime)
  - `acquired_by_actor_id` (string; NOT NULL)
  - `acquired_reason` (string; NOT NULL)
  - `acquired_at` (datetime; NOT NULL)
  - `released_at` (datetime; INDEXED)
  - `released_by_actor_id` (string)
  - `release_reason` (string)
- Relations (for joins):
  - `object` -> `storage_objects` (MANY_TO_ONE; `object_id = id`)

### `storage_object_access_logs` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `object_id` (uuid; INDEXED, NOT NULL)
  - `actor_type` (string; NOT NULL)
  - `actor_id` (string; INDEXED, NOT NULL)
  - `action` (string; INDEXED, NOT NULL)
  - `allowed` (boolean; INDEXED, NOT NULL)
  - `denial_reason` (string)
  - `holder_type` (string)
  - `holder_id` (string)
  - `ip_address` (string; PII_MASKED)
  - `request_id` (string)
  - `bytes_served` (bigint)
  - `occurred_at` (datetime; INDEXED, NOT NULL)
- Relations (for joins):
  - `object` -> `storage_objects` (MANY_TO_ONE; `object_id = id`)

### `report_asset_bundle_entries` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `bundle_id` (uuid; INDEXED, NOT NULL)
  - `relative_path` (string; INDEXED, NOT NULL)
  - `mime_type` (string; NOT NULL)
  - `sha256` (string; NOT NULL)
  - `byte_size` (int; NOT NULL)
  - `storage_object_id` (uuid; INDEXED)
  - `created_at` (datetime; NOT NULL)
- Relations (for joins):
  - `storageObject` -> `storage_objects` (MANY_TO_ONE; `storage_object_id = id`)

### `dispute_attachments` — PAYMENTS
- Access: authorities `merchant:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `dispute_id` (uuid; INDEXED, NOT NULL)
  - `merchant_id` (uuid; INDEXED, NOT NULL)
  - `storage_object_id` (uuid; INDEXED, NOT NULL)
  - `label` (string; NOT NULL)
  - `uploaded_by_id` (string; NOT NULL)
  - `created_at` (datetime; NOT NULL)
- Relations (for joins):
  - `dispute` -> `disputes` (MANY_TO_ONE; `dispute_id = id`)
  - `merchant` -> `merchants` (MANY_TO_ONE; `merchant_id = id`)
  - `storageObject` -> `storage_objects` (MANY_TO_ONE; `storage_object_id = id`)

### `aml_case_evidence` — COMPLIANCE_AML
- Access: authorities `aml:read`, `compliance:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `aml_case_id` (uuid; INDEXED, NOT NULL)
  - `storage_object_id` (uuid; INDEXED, NOT NULL)
  - `evidence_type` (string; NOT NULL)
  - `notes` (string)
  - `uploaded_by_id` (string; NOT NULL)
  - `created_at` (datetime; NOT NULL)
- Relations (for joins):
  - `amlCase` -> `aml_cases` (MANY_TO_ONE; `aml_case_id = id`)
  - `storageObject` -> `storage_objects` (MANY_TO_ONE; `storage_object_id = id`)

### `system_execution_plane` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (int; INDEXED, NOT NULL)
  - `plane` (string; NOT NULL)
  - `allow_fake_rails` (boolean; NOT NULL)
  - `live_sync_revision` (int; NOT NULL)
  - `last_synced_from_live` (datetime)
  - `updated_at` (datetime; NOT NULL)
- Relations: none

### `sandbox_sync_audits` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: filter `merchant_id` by `report.merchant_scope_input_key`.
- Columns:
  - `id` (string; INDEXED, NOT NULL)
  - `sync_type` (string; INDEXED, NOT NULL)
  - `merchant_id` (uuid; INDEXED)
  - `actor_id` (uuid)
  - `actor_role` (string)
  - `blueprint_revision` (int; NOT NULL)
  - `summary_json` (json; NOT NULL)
  - `created_at` (datetime; INDEXED, NOT NULL)
- Relations: none

### `academy_certificates` — OPERATIONS
- Access: authorities `operator:read`
- Merchant scopable: no (back-office only).
- Columns:
  - `id` (uuid; INDEXED, NOT NULL)
  - `public_id` (string; INDEXED, NOT NULL)
  - `display_id` (string; INDEXED, NOT NULL)
  - `user_id` (uuid; INDEXED, NOT NULL)
  - `track_id` (string; INDEXED, NOT NULL)
  - `badge_code` (string; NOT NULL)
  - `holder_name` (string; NOT NULL)
  - `earned_at` (datetime; INDEXED, NOT NULL)
  - `expires_at` (datetime; INDEXED, NOT NULL)
  - `content_version` (string; NOT NULL)
  - `status` (enum:AcademyCertificateStatus {ACTIVE | SUPERSEDED | REVOKED}; INDEXED, NOT NULL)
  - `revoked_at` (datetime)
  - `revoked_by_user_id` (uuid; INDEXED)
  - `revocation_reason` (string)
  - `created_at` (datetime; NOT NULL)
  - `updated_at` (datetime; NOT NULL)
- Relations (for joins):
  - `user` -> `users` (MANY_TO_ONE; `user_id = id`)
  - `revokedBy` -> `users` (MANY_TO_ONE; `revoked_by_user_id = id`)

## 4. Dataset Reference
- A dataset has `dataset_id`, `description`, `from_model`, `from_alias`, optional `joins`, `select`, optional `where`, `group_by`, `having`, `window_fields`, `order_by` and `limit`.
- `select[]`: `alias` (identifier), optional `table_alias`, `column`, `expression` (COLUMN, COALESCE_ZERO, DATE_TRUNC_HOUR/DAY/WEEK/MONTH, MINOR_TO_MAJOR_DECIMAL, SIGNED_JOURNAL_AMOUNT, CASE_WHEN_ENUM, AGE_DAYS), optional `aggregate` (COUNT, COUNT_DISTINCT, SUM, AVG, MIN, MAX, SUM_DEBIT_MINOR, SUM_CREDIT_MINOR), optional `case_map`, `format_hint` (RAW, CURRENCY_MINOR, DECIMAL_2, DECIMAL_4, PERCENT_BPS, PERCENT_RATIO, DATE_ISO, DATETIME_ISO, ENUM_TRANSLATED, INTEGER).
- `AGE_DAYS` turns a datetime column into fractional days since now (use with AVG/MAX/etc); it is the supported way to compute an average age. Never apply AVG directly to a datetime column.
- Minor-unit columns (`*_minor`, documented as minor scale) are already in minor units; use `format_hint: CURRENCY_MINOR` and do not divide again.
- `where` is a recursive `PREDICATE` / `GROUP` tree. Predicate operators: `eq, neq, gt, gte, lt, lte, between, in, not_in, is_null, is_not_null, ilike_prefix`.
- A predicate `binding` is one of: `{ source: "INPUT", input_key, range_bound?: START|END|BOTH, omit_if_empty?: boolean }`, `{ source: "LITERAL", value }`, or `{ source: "CONTEXT", context_key: ACTOR_USER_ID|NOW_UTC|TODAY_START_UTC|DEFAULT_CURRENCY }`.
- There is no `gte_lte` operator. Write a gte+lte pair (two predicates: `gte` with `range_bound: START`, `lte` with `range_bound: END`) bound to the same daterange input, or one `between` with `range_bound: BOTH`.
- `joins[]`: `join_type` (INNER/LEFT), `relation_name` (must exist on the base model), `target_model`, unique `alias`, optional `additional_on` (same predicate tree).
- **Joined-column rule:** a select or predicate that targets a joined model MUST set `table_alias` to the join alias. Without `table_alias`, the column is resolved on the base model and fails with `UNKNOWN_COLUMN`.
- **Missing-column rule:** if a requested field is not on the chosen model, check the model's Relations. Join the related model that owns the field and select it with that join alias; do not invent a column.
- `group_by` and `order_by` reference select aliases (preferred) or base-model columns. With `GROUP BY`, order/window references must be grouped aliases.
- `having[]`: `select_alias`, op (`gt,gte,lt,lte,eq,neq`) and numeric `value`; the alias must be an aggregate.
- `window_fields[]`: `alias`, `window_fn` (RUNNING_SUM, ROW_NUMBER, RANK, PERCENT_OF_TOTAL), `target_field`, optional `partition_by`, optional `order_by`. Window functions run over the full filtered result before the dataset limit; the alias becomes section-addressable.

## 5. Transform Reference
`transforms[]` use `operation` (the alias `kind` is accepted). Only JOIN_DATASETS, PIVOT_DATASET and COMPARE_WITH_ASSET create a new dataset via `output_dataset_id`.
- **COMPUTE_COLUMN does NOT create a dataset.** It adds (or replaces) `output_column` on `target_dataset_id`; there is no `output_dataset_id` field. To compute two derived columns, run two COMPUTE_COLUMN transforms with the same `target_dataset_id` and different `output_column` values. Example: target_dataset_id `daily`, output_column `share`, formula `PERCENTAGE_SHARE`, left_operand `volume`; then a second transform targeting `daily` with output_column `rate`.
- **COMPUTE_COLUMN fields**: `target_dataset_id`, `output_column`, `formula` (ADD, SUBTRACT, MULTIPLY, SAFE_DIVIDE, PERCENTAGE_SHARE, VARIANCE_BPS), `left_operand`, optional `right_operand` (required unless `PERCENTAGE_SHARE`), optional `format_hint`.
- **JOIN_DATASETS**: `output_dataset_id`, `left_dataset_id`, `right_dataset_id`, `join_type` (INNER/LEFT/FULL), `on_left_key`, `on_right_key`.
- **PIVOT_DATASET**: `source_dataset_id`, `output_dataset_id`, `row_key`, `column_key`, `value_key`, `aggregation` (SUM/COUNT/FIRST).
- **COMPARE_WITH_ASSET**: `source_dataset_id`, `asset_key`, `output_dataset_id`, `match_keys`, `compare_fields[]` with `dataset_field`, `asset_field`, optional `output_field`, `tolerance_minor`. Output includes source fields, `_asset_matched`, `_has_discrepancy`, `<dataset_field>_expected`, `<dataset_field>_variance`, and the asset target field.

## 6. Section Reference
- **KPI_GRID**: `section_id`, optional `title_i18n_key`, `columns` (2-3, max 3 per row), `cards[]` with `label_i18n_key`, `dataset_id`, `value_field`, optional `row_index`, `delta_field`, `delta_format_hint` (use PERCENT_BPS for basis-point deltas), `format_hint` (RAW, CURRENCY_MINOR, DECIMAL_2, PERCENT_RATIO, INTEGER), `tone` (NEUTRAL, PRIMARY, SUCCESS, WARNING, DANGER). Prefer 3 or 6 headline cards.
- **Tone vocabulary:** KPI card tones are NEUTRAL/PRIMARY/SUCCESS/WARNING/DANGER; badge tones are NEUTRAL/SUCCESS/WARNING/DANGER/INFO. Do not use INFO on a KPI card or PRIMARY on a badge.
- **DATA_TABLE**: `section_id`, optional title, REQUIRED `subtitle_i18n_key` (one short descriptive sentence), `dataset_id`, `columns[]` with `field`, `header_i18n_key`, `align` (START/CENTER/END), optional `width_percent` (3-80), `format_hint` (includes BADGE), `summary_footer` (NONE, SUM, AVG, COUNT, MIN, MAX, LABEL_TOTAL), optional `badge_tone_map`; plus `repeat_header_on_page_break`, `avoid_row_split`, `zebra_striping`.
- **Badge tones:** `badge_tone_map` values MUST be one of `NEUTRAL`, `SUCCESS`, `WARNING`, `DANGER`, `INFO`; map enum values to tones, for example PENDING to WARNING and PROCESSING to INFO. `PRIMARY` is only a KPI card tone, not a badge tone.
- **CHART**: `section_id`, REQUIRED `title_i18n_key`, REQUIRED `subtitle_i18n_key` (one short descriptive sentence), `dataset_id`, `chart_kind` (BAR, STACKED_BAR, LINE, AREA, PIE, DONUT, COMBO_BAR_LINE, WATERFALL, HEATMAP), `height_mm` (35-180), `width_percent` (30-100), `x_field`, optional `x_label_i18n_key`, `y_axis_format` (CURRENCY_MINOR, INTEGER, DECIMAL_2, PERCENT_RATIO), `series[]` (1-8) with `field`, `label_i18n_key`, optional `type_override` (bar/line/area), `color_hex` (#RRGGBB), `show_value_labels`.
- **Chart layout:** `width_percent: 100` means the chart owns a full row. A chart below 100% is centered; consecutive charts below 100% are paired side by side (max two) and the row is centered. Use 100 for a single wide chart and 50 for an intentional pair; never rely on the renderer to squeeze more than two charts into one row.
- **Chart descriptions:** the subtitle is rendered as a small paragraph between the title and the chart. Do not put dataset values in it; describe what the chart shows.
- **VECTOR_DRAW**: `section_id`, optional title, `draw_kind` (FLOW_DIAGRAM, SETTLEMENT_WATERFALL_DIAGRAM, DECLARATIVE_SVG_CANVAS), `height_mm` (25-180), `view_box` { width, height } (or SVG string), optional `dataset_id`, `nodes[]` (node_id, shape RECT/BAR/ROUNDED_RECT/PILL/DIAMOND/CIRCLE, x/y/width/height, `label_i18n_key`, optional `value_binding`, colors) and `edges[]` (from_node_id, to_node_id, optional label, style, color). BAR is a rectangle; use it for waterfall bars. Give nodes enough width/height for their label and value; the renderer wraps text and pads it, but very small nodes force tiny text.
- **HTML_TEMPLATE**: `section_id`, optional `title_i18n_key`/`dataset_id`, `html_template`, `scoped_css`. ONLY `{{$t.key}}` translation tokens and `asset://key` are supported. No dataset bindings, no scripts, no external URLs.
- **HTML_TEMPLATE typography:** keep narrative blocks compact (body <= 8.5pt, headings <= 10pt) and short enough to fit one page; the renderer keeps small HTML sections together instead of splitting a heading from its list.
- **Global print CSS:** do not set `overflow-wrap:anywhere` on `td,th` or `table` in `global_scoped_css`; it breaks status/chip words and numbers. Use the renderer's table classes and `scoped_css` only for colours or spacing.
- **IMAGE_BANNER**: `section_id`, `asset_key`, optional `caption_i18n_key`, `align` (START/CENTER/END), `max_height_mm` (10-160).
- **PAGE_BREAK**: `section_id`, optional `orientation_after` (PORTRAIT/LANDSCAPE).
- Every section may declare `visibility: { when: ALWAYS|DATASET_NOT_EMPTY|DATASET_EMPTY|INPUT_EQUALS, dataset_id?, input_key?, equals_value? }`. Use visibility sparingly; the Studio preview renders all sections with mock data.

## 7. Input and Asset Reference
- Inputs: `key`, `label_i18n_key`, optional `help_i18n_key`/`placeholder_i18n_key`, `type`, `required`, optional `default_value`, `validation` (min, max, min_length, max_length, regex, max_range_days, enum_values, enum_labels_i18n_prefix), optional `autocomplete` (source, depends_on_input, static_filter), `layout_col_span` (3-12).
- Input types: `string`, `uuid`, `number`, `integer`, `amount_minor`, `boolean`, `date`, `datetime`, `daterange`, `enum`, `multi_enum`, `entity_autocomplete`, `entity_multi_autocomplete`.
- Autocomplete sources: `merchants`, `applications`, `gateways`, `payment_rails`, `gl_accounts`, `currencies`, `staff_users`, `aml_cases`, `payment_links`, `pos_terminals`.
- `default_value` accepts a raw literal, a preset object `{ "preset": "TODAY" | "YESTERDAY" | "LAST_7_DAYS" | "LAST_30_DAYS" | "CURRENT_MONTH" | "PREVIOUS_MONTH" }`, or `{ "literal": <value> }`. Range presets are daterange-only.
- A `MERCHANT_FACING`/`BOTH` report MUST declare `report.merchant_scope_input_key`; that input must be `entity_autocomplete` with source `merchants`, and every merchant-scopable dataset/join alias must be filtered by it.
- Assets: declare `asset_key`, flat `file_name`, `mime_type` (image/png, image/jpeg, image/webp, image/svg+xml, application/json, text/csv), `purpose` (VISUAL_IMAGE or COMPARISON_BASELINE_DATA), optional description. Reference visuals as `asset://asset_key`; compare baselines with `COMPARE_WITH_ASSET`.
- **SVG asset hygiene:** produce plain SVG 1.1. Do NOT embed `<metadata>`, C2PA/`c2pa:*` manifests, foreign namespaces, `<script>`, `<style>`, `<foreignObject>`, embedded raster previews, external URLs or event handlers. Minimal `<svg xmlns="http://www.w3.org/2000/svg">` paths/shapes only.
- The asset `.zip` must contain only the flat declared files (no folders, no spec/chrome JSON, no duplicate basenames); file names must match `required_assets[].file_name` exactly.

## 8. Page Layout
- `page_layout`: `paper_size`, `orientation`, `margins_mm`, `header_mode`/`footer_mode`, optional `header_chrome_code`/`footer_chrome_code`, inline template objects, `allow_runtime_chrome_selection`, `global_scoped_css`.
- **Do not author headers/footers.** Keep `header_mode`/`footer_mode` at `GLOBAL_DEFAULT` unless the user explicitly asks for `NONE` or for a registered chrome code. Chrome authoring is a separate Studio workflow.
- The print stylesheet uses A4 content width, fixed-layout tables and wraps long values. Keep table widths <= 100% and use short headers; avoid absolute pixel widths in `scoped_css`.

## 9. Authoring Recipes
### Top-N ranking (e.g. best 10 wallets, merchants or institutions)
1. One dataset with `from_model`, grouped by the entity key + label columns.
2. Aggregate the metric (`SUM`, `COUNT`, `COUNT_DISTINCT`).
3. `order_by` the metric `DESC`, set `limit: N`.
4. Render a `DATA_TABLE` (or a `CHART` BAR) with the ranking fields; add a computed rank with a `ROW_NUMBER` window only if the user asks for an explicit rank.
5. Do not fetch every row and sort in HTML; the dataset `limit` does the top-N.

### Time trend
Use `DATE_TRUNC_DAY`/`DATE_TRUNC_MONTH` on `created_at`, group by the alias, order ascending, render a LINE/AREA chart. Always keep the mandatory `created_at` range predicate.

### Comparison against a target file
Declare the JSON/CSV asset, create the live dataset, then `COMPARE_WITH_ASSET` with `match_keys` and `compare_fields`; render the output fields `_has_discrepancy`, `<field>_expected` and `<field>_variance` in a table with a DANGER badge map.

### Pivot (e.g. environment × rail)
Use `PIVOT_DATASET`, then a `DATA_TABLE` with one explicit row-key column and one `field: "*"` column. The wildcard expands to the data-dependent columns; give it a base `header_i18n_key`.

### Flow diagram
Use `VECTOR_DRAW` with `draw_kind: FLOW_DIAGRAM`, a `view_box` such as `{ "width": 800, "height": 260 }`, nodes with x/y/width/height inside the view box, and edges between existing node ids.

### Cover / narrative block
Use `HTML_TEMPLATE` only for text and `asset://` imagery with `{{$t.key}}` tokens. Put every dynamic number in a `KPI_GRID` or `DATA_TABLE`; HTML templates cannot bind dataset values.

### Wide table
Prefer <= 8 columns. If the user requires more, provide sensible `width_percent` values that sum to <= 100 and short headers; the renderer uses a fixed table layout and wraps long values.

### Complexity budget
- Simple report: 1-3 datasets, 1-6 sections.
- Standard report: 3-8 datasets, 6-20 sections.
- Only exceed 10 datasets/25 sections when the brief explicitly asks for a comprehensive multi-part report; split unrelated questions into separate reports.

## 10. Complete Bilingual Example
```json
{
  "spec_kind": "REPORT_DESCRIPTOR",
  "spec_version": "1.0",
  "report": {
    "code": "merchant-settlement-summary",
    "version": 1,
    "category": "MERCHANT_SETTLEMENT",
    "audience_scope": "BOTH",
    "merchant_scope_input_key": "merchantId",
    "classification": "MERCHANT_CONFIDENTIAL"
  },
  "page_layout": {
    "paper_size": "A4",
    "orientation": "PORTRAIT",
    "header_mode": "GLOBAL_DEFAULT",
    "footer_mode": "GLOBAL_DEFAULT"
  },
  "required_assets": [],
  "suggested_access": {
    "roles": [
      "OPERATOR",
      "FINANCE",
      "SUPPORT"
    ],
    "authorities": [
      "merchant:read"
    ]
  },
  "i18n": {
    "default_locale": "en",
    "prompt_user_when_multi_locale": true,
    "locales": {
      "en": {
        "report.title": "Merchant Settlement Summary",
        "input.merchant": "Target Merchant",
        "input.period": "Statement Period",
        "kpi.title": "Settlement Summary",
        "kpi.total": "Total Movement",
        "table.title": "Daily Turnover",
        "table.day": "Day",
        "table.amount": "Amount"
      },
      "ar": {
        "report.title": "ملخص تسويات التاجر",
        "input.merchant": "التاجر المستهدف",
        "input.period": "فترة الكشف",
        "kpi.title": "ملخص التسوية",
        "kpi.total": "إجمالي الحركة",
        "table.title": "الحركة اليومية",
        "table.day": "اليوم",
        "table.amount": "المبلغ"
      }
    }
  },
  "inputs": [
    {
      "key": "merchantId",
      "label_i18n_key": "input.merchant",
      "type": "entity_autocomplete",
      "required": true,
      "autocomplete": {
        "source": "merchants"
      }
    },
    {
      "key": "periodRange",
      "label_i18n_key": "input.period",
      "type": "daterange",
      "required": true,
      "validation": {
        "max_range_days": 180
      },
      "default_value": {
        "preset": "CURRENT_MONTH"
      }
    }
  ],
  "datasets": [
    {
      "dataset_id": "totals",
      "description": "Merchant payment totals by currency for the selected period",
      "from_model": "payment_attempts",
      "from_alias": "pa",
      "select": [
        {
          "alias": "currency",
          "column": "currency"
        },
        {
          "alias": "total",
          "column": "total_charged_amount_minor",
          "aggregate": "SUM",
          "format_hint": "CURRENCY_MINOR"
        }
      ],
      "where": {
        "kind": "GROUP",
        "logic": "AND",
        "conditions": [
          {
            "kind": "PREDICATE",
            "column": "merchant_id",
            "op": "eq",
            "binding": {
              "source": "INPUT",
              "input_key": "merchantId"
            }
          },
          {
            "kind": "PREDICATE",
            "column": "created_at",
            "op": "between",
            "binding": {
              "source": "INPUT",
              "input_key": "periodRange",
              "range_bound": "BOTH"
            }
          }
        ]
      },
      "group_by": [
        "currency"
      ],
      "limit": 10
    }
  ],
  "transforms": [],
  "sections": [
    {
      "section_type": "KPI_GRID",
      "section_id": "kpis",
      "title_i18n_key": "kpi.title",
      "columns": 2,
      "cards": [
        {
          "label_i18n_key": "kpi.total",
          "dataset_id": "totals",
          "value_field": "total",
          "format_hint": "CURRENCY_MINOR",
          "tone": "PRIMARY"
        }
      ]
    }
  ]
}
```

## 11. Minimal Top-10 Example (back-office)
```json
{
  "spec_kind": "REPORT_DESCRIPTOR",
  "spec_version": "1.0",
  "report": {
    "code": "top-ten-merchants-by-volume",
    "version": 1,
    "category": "MERCHANT_SETTLEMENT",
    "audience_scope": "BACKOFFICE_INTERNAL",
    "classification": "INTERNAL"
  },
  "page_layout": {
    "paper_size": "A4",
    "orientation": "PORTRAIT",
    "header_mode": "GLOBAL_DEFAULT",
    "footer_mode": "GLOBAL_DEFAULT"
  },
  "required_assets": [],
  "suggested_access": {
    "roles": [
      "OPERATOR",
      "FINANCE"
    ],
    "authorities": [
      "merchant:read"
    ]
  },
  "i18n": {
    "default_locale": "en",
    "prompt_user_when_multi_locale": true,
    "locales": {
      "en": {
        "report.title": "Top 10 Merchants by Volume",
        "input.period": "Period",
        "table.title": "Top Merchants",
        "table.merchant": "Merchant",
        "table.attempts": "Attempts",
        "table.volume": "Volume"
      },
      "ar": {
        "report.title": "أفضل 10 تجار حسب الحجم",
        "input.period": "الفترة",
        "table.title": "أفضل التجار",
        "table.merchant": "التاجر",
        "table.attempts": "المحاولات",
        "table.volume": "الحجم"
      }
    }
  },
  "inputs": [
    {
      "key": "periodRange",
      "label_i18n_key": "input.period",
      "type": "daterange",
      "required": true,
      "validation": {
        "max_range_days": 180
      },
      "default_value": {
        "preset": "LAST_30_DAYS"
      }
    }
  ],
  "datasets": [
    {
      "dataset_id": "top_merchants",
      "description": "Top merchants by settled volume",
      "from_model": "payment_attempts",
      "from_alias": "pa",
      "joins": [
        {
          "join_type": "LEFT",
          "relation_name": "merchant",
          "target_model": "merchants",
          "alias": "m"
        }
      ],
      "select": [
        {
          "alias": "merchant_id",
          "column": "id",
          "table_alias": "m"
        },
        {
          "alias": "merchant_name",
          "column": "trade_name",
          "table_alias": "m"
        },
        {
          "alias": "attempts",
          "column": "id",
          "aggregate": "COUNT",
          "format_hint": "INTEGER"
        },
        {
          "alias": "volume_minor",
          "column": "total_charged_amount_minor",
          "aggregate": "SUM",
          "format_hint": "CURRENCY_MINOR"
        }
      ],
      "where": {
        "kind": "PREDICATE",
        "column": "created_at",
        "op": "between",
        "binding": {
          "source": "INPUT",
          "input_key": "periodRange",
          "range_bound": "BOTH"
        }
      },
      "group_by": [
        "merchant_id",
        "merchant_name"
      ],
      "order_by": [
        {
          "field": "volume_minor",
          "direction": "DESC"
        }
      ],
      "limit": 10
    }
  ],
  "transforms": [],
  "sections": [
    {
      "section_type": "DATA_TABLE",
      "section_id": "top_table",
      "title_i18n_key": "table.title",
      "dataset_id": "top_merchants",
      "columns": [
        {
          "field": "merchant_name",
          "header_i18n_key": "table.merchant",
          "width_percent": 50
        },
        {
          "field": "attempts",
          "header_i18n_key": "table.attempts",
          "align": "END",
          "width_percent": 20,
          "format_hint": "INTEGER"
        },
        {
          "field": "volume_minor",
          "header_i18n_key": "table.volume",
          "align": "END",
          "width_percent": 30,
          "format_hint": "CURRENCY_MINOR"
        }
      ]
    }
  ]
}
```

## Required Output
Return only the migrated JSON object. Before returning, run the target transcript's mandatory self-validation checklist.