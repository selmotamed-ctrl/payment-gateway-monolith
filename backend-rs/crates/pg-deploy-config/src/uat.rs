//! UAT fixture credential reference resolution shared by validation and `pgctl`.
//!
//! Non-production local/test deployments resolve each of the four UAT fixture account passwords
//! from its explicit `[uat_studio]` secret reference when present, otherwise from the existing
//! `[admin_bootstrap].dev_password` (`DEV_PASSWORD`) reference. No password value is ever placed
//! in the document.

#![forbid(unsafe_code)]

use crate::model::PgctlConfig;

/// Exact operator-facing message when neither an explicit UAT password nor `DEV_PASSWORD` exists.
pub const UAT_PASSWORD_INPUT_REQUIRED: &str = "[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it.";

/// Effective password reference for one UAT fixture account.
///
/// Returns a trimmed non-empty explicit reference when one is present, otherwise the trimmed
/// non-empty `admin_bootstrap.dev_password` reference. A blank explicit value falls back to
/// `DEV_PASSWORD`; an explicit reference that is present is never replaced by the fallback.
#[must_use]
pub fn uat_password_reference<'a>(
    config: &'a PgctlConfig,
    explicit_ref: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(reference) = explicit_ref
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(reference);
    }
    config
        .admin_bootstrap
        .dev_password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}
