//! Operator-customised notification template resolution, validation on save, and recipient
//! locale selection (`E-F17`: Notification templates as data).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::template::{
    extract_template_variables, ConfidentialityClass, NotificationChannel, NotificationLocale,
    NotificationTemplate,
};
use crate::tipping_off::{assert_no_tipping_off, TemplateView, TippingOffRefusal};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTemplateOverride {
    pub code: String,
    pub channel: NotificationChannel,
    pub locale: NotificationLocale,
    pub subject: Option<String>,
    pub body: String,
    pub version: i32,
    pub operator_customized: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateValidationError {
    EmptyBody,
    DisallowedVariables { unknown: Vec<String> },
    TippingOff(TippingOffRefusal),
}

impl std::fmt::Display for TemplateValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyBody => f.write_str("Template body cannot be empty"),
            Self::DisallowedVariables { unknown } => {
                write!(f, "Unknown template variables: {}", unknown.join(", "))
            }
            Self::TippingOff(r) => write!(f, "Tipping-off policy refused template: {r:?}"),
        }
    }
}

impl std::error::Error for TemplateValidationError {}

/// Validate an admin-edited notification template before persisting (`E-F17`):
/// checks non-empty body, variable allowlist, and the compliance tipping-off guard.
pub fn validate_template_override(
    code: &str,
    subject: Option<&str>,
    body: &str,
    allowed_variables: &BTreeSet<String>,
    confidentiality: ConfidentialityClass,
) -> Result<(), TemplateValidationError> {
    if body.trim().is_empty() {
        return Err(TemplateValidationError::EmptyBody);
    }
    let vars = extract_template_variables(&format!("{} {}", subject.unwrap_or(""), body));
    if !allowed_variables.is_empty() {
        let unknown: Vec<String> = vars
            .into_iter()
            .filter(|v| !allowed_variables.contains(v))
            .collect();
        if !unknown.is_empty() {
            return Err(TemplateValidationError::DisallowedVariables { unknown });
        }
    }
    let view = TemplateView {
        code: Some(code),
        confidentiality,
        subject_template: subject,
        body_template: body,
    };
    assert_no_tipping_off(&view).map_err(TemplateValidationError::TippingOff)?;
    Ok(())
}

/// Resolve the winning template: code-owned templates always beat non-customised rows, while
/// operator-customised rows override non-auth templates (`E-F17`).
#[must_use]
pub fn resolve_template<'a>(
    code: &str,
    channel: NotificationChannel,
    preferred_locale: NotificationLocale,
    auth_code_owned: bool,
    code_defaults: &'a [NotificationTemplate],
    db_rows: &'a [StoredTemplateOverride],
) -> Option<(&'a str, Option<&'a str>)> {
    if !auth_code_owned {
        if let Some(custom) = db_rows.iter().find(|r| {
            r.code == code
                && r.channel == channel
                && r.locale == preferred_locale
                && r.operator_customized
        }) {
            return Some((custom.body.as_str(), custom.subject.as_deref()));
        }
    }
    let matched = code_defaults
        .iter()
        .find(|t| t.code() == code && t.channel() == channel)?;
    let body = matched
        .body_template(preferred_locale)
        .or_else(|| matched.body_template(NotificationLocale::En))?;
    let subject = matched
        .subject_template(preferred_locale)
        .or_else(|| matched.subject_template(NotificationLocale::En));
    Some((body, subject))
}

/// Operator-edited `notification_templates` row as the delivery path reads it (`E-F17`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorTemplateRow {
    pub code: String,
    pub channel: NotificationChannel,
    pub locale: NotificationLocale,
    pub subject: Option<String>,
    pub body: String,
    pub confidentiality: ConfidentialityClass,
}

/// Where the delivered template came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateSource {
    /// The code-owned built-in (`NotificationTemplate`).
    BuiltIn,
    /// The operator row from `notification_templates`.
    Operator,
}

/// The template the delivery path renders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedTemplate {
    pub code: String,
    pub subject: Option<String>,
    pub body: String,
    pub confidentiality: ConfidentialityClass,
    pub source: TemplateSource,
    /// Set when an operator row existed but was refused (the built-in was used instead).
    pub operator_refusal: Option<TemplateValidationError>,
}

/// The code-owned built-in for `(code, channel)`, when one exists with text for the locale (EN
/// fallback).
#[must_use]
pub fn builtin_template(
    code: &str,
    channel: NotificationChannel,
    locale: NotificationLocale,
) -> Option<SelectedTemplate> {
    let matched = NotificationTemplate::ALL
        .iter()
        .copied()
        .find(|t| t.code() == code && t.channel() == channel)?;
    let body = matched
        .body_template(locale)
        .or_else(|| matched.body_template(NotificationLocale::En))?;
    let subject = matched
        .subject_template(locale)
        .or_else(|| matched.subject_template(NotificationLocale::En));
    Some(SelectedTemplate {
        code: code.to_owned(),
        subject: subject.map(str::to_owned),
        body: body.to_owned(),
        confidentiality: matched.confidentiality(),
        source: TemplateSource::BuiltIn,
        operator_refusal: None,
    })
}

/// True for the authentication templates whose text stays code-owned (one-time codes and
/// invitation tokens): an operator row never replaces them.
#[must_use]
pub fn is_auth_code_owned(code: &str) -> bool {
    matches!(
        code,
        "LOGIN_MFA"
            | "EMAIL_VERIFICATION"
            | "PASSWORD_RESET"
            | "PASSWORD_CHANGED"
            | "STAFF_INVITATION"
    )
}

/// Validate one operator row before delivery: [`validate_template_override`] plus the strict
/// raw-text AML marker test for every non-`INTERNAL` class (an operator template that names an
/// AML concept in its prose is refused even without a placeholder).
pub fn validate_operator_row(row: &OperatorTemplateRow) -> Result<(), TemplateValidationError> {
    validate_template_override(
        &row.code,
        row.subject.as_deref(),
        &row.body,
        &BTreeSet::new(),
        row.confidentiality,
    )?;
    if !row.confidentiality.is_internal()
        && (crate::tipping_off::contains_aml_marker(&row.body)
            || row
                .subject
                .as_deref()
                .is_some_and(crate::tipping_off::contains_aml_marker))
    {
        return Err(TemplateValidationError::TippingOff(
            TippingOffRefusal::TemplateReferencesAml {
                code: Some(row.code.clone()),
                confidentiality: row.confidentiality,
            },
        ));
    }
    Ok(())
}

/// Choose the delivered template (`E-F17` template store):
///
/// 1. authentication templates are always the code-owned built-in;
/// 2. otherwise a valid operator row wins;
/// 3. an operator row refused by validation (empty, tipping-off) falls back to the built-in, and
///    the refusal is reported in [`SelectedTemplate::operator_refusal`];
/// 4. with no usable row and no built-in the result is `Err` (refusal) or `Ok(None)` (not found).
pub fn select_delivery_template(
    code: &str,
    channel: NotificationChannel,
    locale: NotificationLocale,
    operator_row: Option<&OperatorTemplateRow>,
) -> Result<Option<SelectedTemplate>, TemplateValidationError> {
    let builtin = builtin_template(code, channel, locale);
    if is_auth_code_owned(code) {
        if let Some(builtin) = builtin {
            return Ok(Some(builtin));
        }
    }
    let Some(row) = operator_row else {
        return Ok(builtin);
    };
    match validate_operator_row(row) {
        Ok(()) => Ok(Some(SelectedTemplate {
            code: row.code.clone(),
            subject: row.subject.clone(),
            body: row.body.clone(),
            confidentiality: row.confidentiality,
            source: TemplateSource::Operator,
            operator_refusal: None,
        })),
        Err(refusal) => match builtin {
            Some(mut builtin) => {
                builtin.operator_refusal = Some(refusal);
                Ok(Some(builtin))
            }
            None => Err(refusal),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_aml_variables_on_merchant_facing_template_and_resolves_overrides() {
        let allowed: BTreeSet<String> = ["amount", "reference"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let bad = validate_template_override(
            "PAYMENT_RECEIPT",
            Some("Receipt"),
            "Blocked for {{aml_case_id}} {{amount}}",
            &BTreeSet::new(),
            ConfidentialityClass::Merchant,
        );
        assert!(matches!(bad, Err(TemplateValidationError::TippingOff(_))));

        let bad_var = validate_template_override(
            "PAYMENT_RECEIPT",
            Some("Receipt"),
            "Blocked {{aml_case_id}}",
            &allowed,
            ConfidentialityClass::Merchant,
        );
        assert!(matches!(
            bad_var,
            Err(TemplateValidationError::DisallowedVariables { .. })
        ));

        let ok = validate_template_override(
            "PAYMENT_RECEIPT",
            Some("Receipt {{reference}}"),
            "Paid {{amount}}",
            &allowed,
            ConfidentialityClass::Merchant,
        );
        assert!(ok.is_ok());

        // Auth code-owned templates stay code-owned even if an override exists.
        let overrides = vec![StoredTemplateOverride {
            code: "LOGIN_MFA".to_owned(),
            channel: NotificationChannel::Sms,
            locale: NotificationLocale::En,
            subject: None,
            body: "Tampered".to_owned(),
            version: 2,
            operator_customized: true,
            updated_at: Utc::now(),
        }];
        let resolved = resolve_template(
            "LOGIN_MFA",
            NotificationChannel::Sms,
            NotificationLocale::En,
            true,
            &[NotificationTemplate::LoginMfaSms],
            &overrides,
        )
        .expect("code default wins");
        assert_ne!(resolved.0, "Tampered");

        // Non-auth templates allow operator_customized override.
        let receipt_override = vec![StoredTemplateOverride {
            code: "PAYMENT_RECEIPT".to_owned(),
            channel: NotificationChannel::Email,
            locale: NotificationLocale::En,
            subject: Some("Custom Subject".to_owned()),
            body: "Custom Body".to_owned(),
            version: 1,
            operator_customized: true,
            updated_at: Utc::now(),
        }];
        let overridden = resolve_template(
            "PAYMENT_RECEIPT",
            NotificationChannel::Email,
            NotificationLocale::En,
            false,
            &[],
            &receipt_override,
        )
        .expect("custom row wins");
        assert_eq!(overridden, ("Custom Body", Some("Custom Subject")));
    }

    fn row(code: &str, body: &str, class: ConfidentialityClass) -> OperatorTemplateRow {
        OperatorTemplateRow {
            code: code.to_owned(),
            channel: NotificationChannel::Email,
            locale: NotificationLocale::En,
            subject: Some("Subject".to_owned()),
            body: body.to_owned(),
            confidentiality: class,
        }
    }

    #[test]
    fn delivery_selection_prefers_valid_operator_rows_and_falls_back_on_refusal() {
        // Auth templates stay code-owned.
        let tampered = row(
            "LOGIN_MFA",
            "Tampered {{code}}",
            ConfidentialityClass::Internal,
        );
        let chosen = select_delivery_template(
            "LOGIN_MFA",
            NotificationChannel::Email,
            NotificationLocale::En,
            Some(&tampered),
        )
        .expect("ok")
        .expect("built-in");
        assert_eq!(chosen.source, TemplateSource::BuiltIn);
        assert_ne!(chosen.body, tampered.body);

        // A clean operator row wins for a non-auth code.
        let clean = row(
            "PAYMENT_RECEIPT",
            "Paid {{amount}}",
            ConfidentialityClass::Merchant,
        );
        let chosen = select_delivery_template(
            "PAYMENT_RECEIPT",
            NotificationChannel::Email,
            NotificationLocale::En,
            Some(&clean),
        )
        .expect("ok")
        .expect("operator");
        assert_eq!(chosen.source, TemplateSource::Operator);

        // AML prose in a merchant template is refused; no built-in exists, so the refusal stands.
        let leaky = row(
            "PAYMENT_RECEIPT",
            "Held for sanctions review {{amount}}",
            ConfidentialityClass::Merchant,
        );
        assert!(matches!(
            select_delivery_template(
                "PAYMENT_RECEIPT",
                NotificationChannel::Email,
                NotificationLocale::En,
                Some(&leaky),
            ),
            Err(TemplateValidationError::TippingOff(_))
        ));

        // No row and no built-in: not found.
        assert_eq!(
            select_delivery_template(
                "UNKNOWN",
                NotificationChannel::Email,
                NotificationLocale::En,
                None
            ),
            Ok(None)
        );
    }
}
