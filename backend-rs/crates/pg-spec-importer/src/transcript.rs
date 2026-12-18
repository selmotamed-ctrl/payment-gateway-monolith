//! The self-contained "AI Onboarding Kit" the admin hands to an external AI.
//!
//! Port of `core-back/engine/specImporter/TranscriptBuilder.ts` (633 lines). The template, the two
//! gold-standard examples and the committed `z.toJSONSchema` artefact are byte-identical to the TS
//! builder: the GET `/gateways/ai-transcript` body must not drift.
//!
//! The generated markdown embeds `generatedAt`; the route passes the request time, tests pin a
//! deterministic instant.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Map, Value};

const PROVIDER_SOURCES: [&str; 2] = ["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"];
const PROVIDER_ENVIRONMENTS: [&str; 3] = ["EMULATOR", "SANDBOX", "PRODUCTION"];
const PROVIDER_PROVENANCES: [&str; 4] = ["MANUAL", "PROVIDER_IMPORT", "EMULATOR_FIXTURE", "SEED"];

use crate::schema::{
    SPEC_AMOUNT_FORMATS, SPEC_AMOUNT_ROUNDING, SPEC_AUTH_APPLY, SPEC_AUTH_METHODS,
    SPEC_BODY_FORMATS, SPEC_CANONICALIZATION_MODES, SPEC_CANONICAL_STATUSES, SPEC_CHANNEL_TYPES,
    SPEC_COLLECTION_MODES, SPEC_CONTENT_TYPES, SPEC_CREDENTIAL_POLICIES, SPEC_CRYPTO_ALGORITHMS,
    SPEC_CRYPTO_PURPOSES, SPEC_ENVIRONMENTS, SPEC_ERROR_CLASSIFICATIONS, SPEC_FLOW_PHASES,
    SPEC_GATEWAY_KINDS, SPEC_KEY_ENCODINGS, SPEC_OUTPUT_ENCODINGS, SPEC_OUTPUT_STORES,
    SPEC_PARAMETER_PLACES, SPEC_PARAMETER_SOURCES, SPEC_RAIL_FIELD_TYPES, SPEC_RETRY_POLICIES,
    SPEC_ROUTING_STRATEGIES, SPEC_SENSITIVITY, SPEC_SIDE_EFFECTS, SPEC_STATUS_OPS,
    SPEC_STEP_METHODS, SPEC_STEP_TYPES, SPEC_TRANSFORM_OPERATIONS, SPEC_VERIFY_METHODS,
    SPEC_VERSION,
};

/// The committed `z.toJSONSchema(IntegrationSpecSchema, { io: "input", target: "draft-2020-12" })`
/// document, pretty-printed exactly as `JSON.stringify(schema, null, 2)` prints it.
pub const JSON_SCHEMA_ARTEFACT: &str = include_str!("../assets/ai-integration-schema.json");

const TEMPLATE: &str = include_str!("transcript_template.txt");
const OTP_EXAMPLE: &str = include_str!("transcript_otp_example.txt");
const REDIRECT_EXAMPLE: &str = include_str!("transcript_redirect_example.txt");
const GENERIC_HINT: &str = include_str!("transcript_hint_generic.txt");

/// A rail shape the admin selected when downloading the kit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailKind {
    OtpPull,
    Redirect,
    Embedded,
    QrDisplay,
    PushApproval,
    Hybrid,
}

impl RailKind {
    pub const ALL: [Self; 6] = [
        Self::OtpPull,
        Self::Redirect,
        Self::Embedded,
        Self::QrDisplay,
        Self::PushApproval,
        Self::Hybrid,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OtpPull => "OTP_PULL",
            Self::Redirect => "REDIRECT",
            Self::Embedded => "EMBEDDED",
            Self::QrDisplay => "QR_DISPLAY",
            Self::PushApproval => "PUSH_APPROVAL",
            Self::Hybrid => "HYBRID",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }

    /// `railKind.toLowerCase()` for the filename.
    #[must_use]
    pub fn file_slug(self) -> String {
        self.as_str().to_ascii_lowercase()
    }
}

/// `TranscriptKit`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptKit {
    pub filename: String,
    pub content_type: String,
    pub spec_version: String,
    pub markdown: String,
    /// The closed lists, also returned structurally for the UI.
    pub vocabulary: Map<String, Value>,
}

fn array(values: &[&str]) -> Value {
    Value::Array(
        values
            .iter()
            .map(|value| Value::String((*value).to_owned()))
            .collect(),
    )
}

fn vocabulary() -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("auth_methods".to_owned(), array(&SPEC_AUTH_METHODS));
    map.insert("auth_apply".to_owned(), array(&SPEC_AUTH_APPLY));
    map.insert("gateway_kinds".to_owned(), array(&SPEC_GATEWAY_KINDS));
    map.insert("environments".to_owned(), array(&SPEC_ENVIRONMENTS));
    map.insert("provider_sources".to_owned(), array(&PROVIDER_SOURCES));
    map.insert(
        "provider_environments".to_owned(),
        array(&PROVIDER_ENVIRONMENTS),
    );
    map.insert(
        "provider_provenances".to_owned(),
        array(&PROVIDER_PROVENANCES),
    );
    map.insert("flow_phases".to_owned(), array(&SPEC_FLOW_PHASES));
    map.insert("step_types".to_owned(), array(&SPEC_STEP_TYPES));
    map.insert("step_methods".to_owned(), array(&SPEC_STEP_METHODS));
    map.insert("side_effects".to_owned(), array(&SPEC_SIDE_EFFECTS));
    map.insert("retry_policies".to_owned(), array(&SPEC_RETRY_POLICIES));
    map.insert("content_types".to_owned(), array(&SPEC_CONTENT_TYPES));
    map.insert("parameter_places".to_owned(), array(&SPEC_PARAMETER_PLACES));
    map.insert(
        "parameter_sources".to_owned(),
        array(&SPEC_PARAMETER_SOURCES),
    );
    map.insert("output_stores".to_owned(), array(&SPEC_OUTPUT_STORES));
    map.insert("status_ops".to_owned(), array(&SPEC_STATUS_OPS));
    map.insert(
        "canonical_statuses".to_owned(),
        array(&SPEC_CANONICAL_STATUSES),
    );
    map.insert("collection_modes".to_owned(), array(&SPEC_COLLECTION_MODES));
    map.insert("rail_field_types".to_owned(), array(&SPEC_RAIL_FIELD_TYPES));
    map.insert("sensitivity".to_owned(), array(&SPEC_SENSITIVITY));
    map.insert(
        "credential_policies".to_owned(),
        array(&SPEC_CREDENTIAL_POLICIES),
    );
    map.insert(
        "routing_strategies".to_owned(),
        array(&SPEC_ROUTING_STRATEGIES),
    );
    map.insert(
        "crypto_algorithms".to_owned(),
        array(&SPEC_CRYPTO_ALGORITHMS),
    );
    map.insert("crypto_purposes".to_owned(), array(&SPEC_CRYPTO_PURPOSES));
    map.insert("key_encodings".to_owned(), array(&SPEC_KEY_ENCODINGS));
    map.insert("output_encodings".to_owned(), array(&SPEC_OUTPUT_ENCODINGS));
    map.insert(
        "canonicalization_modes".to_owned(),
        array(&SPEC_CANONICALIZATION_MODES),
    );
    map.insert("channel_types".to_owned(), array(&SPEC_CHANNEL_TYPES));
    map.insert("verify_methods".to_owned(), array(&SPEC_VERIFY_METHODS));
    map.insert("body_formats".to_owned(), array(&SPEC_BODY_FORMATS));
    map.insert(
        "error_classifications".to_owned(),
        array(&SPEC_ERROR_CLASSIFICATIONS),
    );
    map.insert("amount_rounding".to_owned(), array(&SPEC_AMOUNT_ROUNDING));
    map.insert("amount_formats".to_owned(), array(&SPEC_AMOUNT_FORMATS));
    map.insert(
        "transform_operations".to_owned(),
        array(&SPEC_TRANSFORM_OPERATIONS),
    );
    map
}

fn examples(rail_kind: Option<RailKind>) -> &'static str {
    match rail_kind {
        Some(RailKind::OtpPull | RailKind::Hybrid) => OTP_EXAMPLE,
        Some(RailKind::Redirect | RailKind::Embedded) => REDIRECT_EXAMPLE,
        _ => GENERIC_EXAMPLE,
    }
}

/// Both examples joined exactly like the TS template interpolation:
/// `` `${otpExample}\n\n---\n\n${redirectExample}` ``.
const GENERIC_EXAMPLE: &str = include_str!("transcript_generic_examples.txt");

fn hint(rail_kind: Option<RailKind>) -> String {
    match rail_kind {
        Some(kind) => format!(
            "The admin selected the **{}** shape, so this transcript focuses on it (the full schema in section 3 still applies).",
            kind.as_str()
        ),
        None => GENERIC_HINT.to_owned(),
    }
}

/// Builds the onboarding kit.
///
/// `generated_at` is the request time in production and a pinned instant in tests: the TS builder
/// stamps `new Date().toISOString()`.
#[must_use]
pub fn build_transcript_kit(
    rail_kind: Option<RailKind>,
    generated_at: DateTime<Utc>,
) -> TranscriptKit {
    let generated = generated_at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let markdown = TEMPLATE
        .replace("{generated_at}", &generated)
        .replace("{json_schema}", JSON_SCHEMA_ARTEFACT)
        .replace("{rail_kind_hint}", &hint(rail_kind))
        .replace("{examples}", examples(rail_kind));
    TranscriptKit {
        filename: format!(
            "ai-integration-transcript-{}.md",
            rail_kind.map_or_else(|| "generic".to_owned(), RailKind::file_slug)
        ),
        content_type: "text/markdown".to_owned(),
        spec_version: SPEC_VERSION.to_owned(),
        markdown,
        vocabulary: vocabulary(),
    }
}

/// The transcript body as the admin route serialises it (`JSON.stringify` order).
#[must_use]
pub fn transcript_response_body(kit: &TranscriptKit) -> Value {
    serde_json::to_value(kit).unwrap_or(Value::Null)
}
