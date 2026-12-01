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
}
