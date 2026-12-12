//! Golden vectors for the code-owned EN/AR templates and the no-tipping-off guard
//! (`templates.json`).
//!
//! Generated from `core-back/lib/communication/templates.ts` (through the real
//! `ensureCommunicationTemplates` with a capturing fake database) and
//! `core-back/engine/compliance/tippingOff.ts`.

use pg_domain_comms::{
    assert_no_tipping_off, extract_template_variables, redact_aml_payload, render_template,
    ConfidentialityClass, NotificationChannel, NotificationLocale, NotificationTemplate,
    TemplateView,
};
use serde::Deserialize;
use serde_json::{Map, Value};

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/templates.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    render_values: Map<String, Value>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    kind: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    subject_template: Option<String>,
    #[serde(default)]
    body_template: String,
    #[serde(default)]
    confidentiality_class: String,
    #[serde(default)]
    variables: Vec<String>,
    #[serde(default)]
    rendered: String,
    #[serde(default)]
    payload: Map<String, Value>,
    #[serde(default)]
    redacted: Map<String, Value>,
    #[serde(default)]
    outcome: String,
}

fn locale(raw: &str) -> NotificationLocale {
    match raw {
        "EN" => NotificationLocale::En,
        "AR" => NotificationLocale::Ar,
        other => panic!("unexpected locale {other}"),
    }
}

fn channel(raw: &str) -> NotificationChannel {
    match raw {
        "EMAIL" => NotificationChannel::Email,
        "SMS" => NotificationChannel::Sms,
        other => panic!("unexpected channel {other}"),
    }
}

fn class(raw: &str) -> ConfidentialityClass {
    match raw {
        "PUBLIC" => ConfidentialityClass::Public,
        "MERCHANT" => ConfidentialityClass::Merchant,
        "INTERNAL" => ConfidentialityClass::Internal,
        other => panic!("unexpected confidentiality class {other}"),
    }
}

#[test]
fn every_code_owned_template_matches_the_rust_enum() {
    let file: File = serde_json::from_str(VECTOR).expect("template vectors");
    let mut rows = 0;
    for case in &file.cases {
        if case.kind != "row" {
            continue;
        }
        let row = NotificationTemplate::ALL
            .iter()
            .copied()
            .find(|template| {
                template.code() == case.code && template.channel() == channel(&case.channel)
            })
            .unwrap_or_else(|| {
                panic!(
                    "{}: unknown template {}/{}",
                    case.id, case.code, case.channel
                )
            });
        let lang = locale(&case.lang);
        assert_eq!(
            row.subject_template(lang),
            case.subject_template.as_deref(),
            "{}",
            case.id
        );
        assert_eq!(
            row.body_template(lang),
            Some(case.body_template.as_str()),
            "{}",
            case.id
        );
        assert_eq!(
            row.confidentiality(),
            class(&case.confidentiality_class),
            "{}",
            case.id
        );
        assert_eq!(
            extract_template_variables(&case.body_template),
            case.variables,
            "{}",
            case.id
        );
        assert_eq!(
            render_template(
                &case.body_template,
                &Value::Object(file.render_values.clone())
            ),
            case.rendered,
            "{}",
            case.id
        );
        rows += 1;
    }
    assert_eq!(rows, 16);
}

#[test]
fn tipping_off_and_redaction_match_the_typescript_guard() {
    let file: File = serde_json::from_str(VECTOR).expect("template vectors");
    let mut tipping = 0;
    let mut redactions = 0;
    for case in &file.cases {
        match case.kind.as_str() {
            "tippingOff" => {
                let view = TemplateView {
                    code: Some(case.code.as_str()),
                    subject_template: case.subject_template.as_deref(),
                    body_template: case.body_template.as_str(),
                    confidentiality: class(&case.confidentiality_class),
                };
                let allowed = assert_no_tipping_off(&view).is_ok();
                assert_eq!(allowed, case.outcome.starts_with("ALLOW"), "{}", case.id);
                tipping += 1;
            }
            "redact" => {
                let actual = redact_aml_payload(&case.payload, class(&case.confidentiality_class));
                assert_eq!(
                    Value::Object(actual),
                    Value::Object(case.redacted.clone()),
                    "{}",
                    case.id
                );
                redactions += 1;
            }
            _ => {}
        }
    }
    assert_eq!(tipping, 5);
    assert_eq!(redactions, 2);
}
