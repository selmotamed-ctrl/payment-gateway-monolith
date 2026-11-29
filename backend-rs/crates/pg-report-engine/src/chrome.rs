//! Report header/footer (chrome) registry resolution and chrome spec validation.
//!
//! Ports the host-side chrome behaviour the SDK leaves to the caller:
//!
//! - `resolveChrome` (`lib/reportEngineSdk/index.ts`) including the merchant-first default and
//!   `SPECIFIC_CHROME_CODE` lookup, `INLINE_SPEC` synthesis and `NONE`;
//! - `reportChromeDependency` / `chromeOverrideDependency`
//!   (`api/internal/adminReportEngine.ts`), with the same reason codes;
//! - `assertNoChromeAssetKeyCollision`;
//! - `ReportChromeSpecSchema` defaults and constraints plus the chrome i18n/asset diagnostics
//!   (`verifyChrome`), so a save path can validate a chrome document without the route module.
//!
//! The registry is a plain in-memory view: the route builds it from
//! `report_chrome_specs` / `merchant_report_chrome_specs` with the compatibility classifier and
//! keeps the "a broken latest version blocks its code" rule (a code is never silently served by an
//! older version). Nothing here touches a database.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::diagnostics::{ReportDiagnostic, Severity, LAYER_ASSETS, LAYER_STRUCTURE};
use crate::spec::{ChromeMode, ChromeSelection, ReportSpec};

/// `HEADER` / `FOOTER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChromeType {
    /// Page header.
    Header,
    /// Page footer.
    Footer,
}

impl ChromeType {
    /// The wire label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Header => "HEADER",
            Self::Footer => "FOOTER",
        }
    }

    /// Parses the wire label.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "HEADER" => Some(Self::Header),
            "FOOTER" => Some(Self::Footer),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Footer => "footer",
        }
    }

    fn selection(self, selection: &ChromeSelection) -> (ChromeMode, Option<&str>) {
        match self {
            Self::Header => (
                selection.header_mode,
                selection.header_chrome_code.as_deref(),
            ),
            Self::Footer => (
                selection.footer_mode,
                selection.footer_chrome_code.as_deref(),
            ),
        }
    }
}

/// `scope` of a registry entry: platform chrome or merchant-owned chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ChromeScope {
    /// Staff-authored chrome.
    #[default]
    Platform,
    /// Merchant-owned branding chrome.
    Merchant,
}

impl ChromeScope {
    /// The wire label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Platform => "PLATFORM",
            Self::Merchant => "MERCHANT",
        }
    }
}

/// `ReportChromeRegistryEntry` (the SDK contract), owning its JSON document.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeRegistryEntry {
    /// The parsed `ReportChromeSpec` document.
    pub spec: Value,
    /// Platform or merchant chrome.
    pub scope: ChromeScope,
    /// `isDefaultGlobal` (platform default).
    pub is_default_global: bool,
    /// `isDefaultForMerchant` (merchant default).
    pub is_default_for_merchant: bool,
    /// `merchantId` for merchant-owned chrome.
    pub merchant_id: Option<String>,
    /// `DRAFT` / `VERIFIED` / `PUBLISHED` / `ARCHIVED`.
    pub status: String,
    /// `version` when the row has one.
    pub version: Option<i32>,
    /// Stored asset bundle.
    pub asset_bundle_id: Option<String>,
}

impl ChromeRegistryEntry {
    /// `spec.chrome.code`.
    #[must_use]
    pub fn code(&self) -> &str {
        self.spec
            .get("chrome")
            .and_then(|chrome| chrome.get("code"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// `spec.chrome.chrome_type`.
    #[must_use]
    pub fn chrome_type(&self) -> Option<ChromeType> {
        self.spec
            .get("chrome")
            .and_then(|chrome| chrome.get("chrome_type"))
            .and_then(Value::as_str)
            .and_then(ChromeType::from_wire)
    }

    /// `status === "PUBLISHED"`.
    #[must_use]
    pub fn is_published(&self) -> bool {
        self.status == "PUBLISHED"
    }

    /// `spec.required_assets[]` (malformed entries skipped).
    #[must_use]
    pub fn required_assets(&self) -> Vec<ChromeAsset> {
        self.spec
            .get("required_assets")
            .and_then(Value::as_array)
            .map(|assets| {
                assets
                    .iter()
                    .filter_map(|asset| {
                        Some(ChromeAsset {
                            asset_key: asset.get("asset_key")?.as_str()?.to_owned(),
                            file_name: asset.get("file_name")?.as_str()?.to_owned(),
                            mime_type: asset.get("mime_type")?.as_str()?.to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `code@SCOPE#vN` — the value hashed into `verificationSha256`.
    #[must_use]
    pub fn descriptor(&self) -> String {
        format!(
            "{}@{}#v{}",
            self.code(),
            self.scope.as_str(),
            self.version
                .map_or_else(|| "?".to_owned(), |value| value.to_string())
        )
    }
}

/// One `required_assets[]` entry of a chrome spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeAsset {
    /// `asset_key`.
    pub asset_key: String,
    /// `file_name`.
    pub file_name: String,
    /// `mime_type`.
    pub mime_type: String,
}

/// The stored chrome health used by the dependency checks (a broken code blocks its reports).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeHealth {
    /// `code`.
    pub code: String,
    /// `chrome_type`.
    pub chrome_type: Option<ChromeType>,
    /// `isDefaultGlobal`.
    pub is_default_global: bool,
    /// `isDefaultForMerchant`.
    pub is_default_for_merchant: bool,
    /// `status`.
    pub status: String,
    /// The compatibility reason code (`NEEDS_MIGRATION` / `INVALID`), when broken.
    pub reason_code: Option<String>,
}

/// Published chrome plus the broken codes (`ChromeRegistryState`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChromeRegistryState {
    /// Runnable chrome, newest version per code.
    pub entries: Vec<ChromeRegistryEntry>,
    /// Latest version per code that failed compatibility, by code (merchant entries use
    /// `MERCHANT:<code>` keys exactly like the TS map).
    pub broken_by_code: BTreeMap<String, ChromeHealth>,
}

impl ChromeRegistryState {
    /// A state from its entries and broken map.
    #[must_use]
    pub fn new(
        entries: Vec<ChromeRegistryEntry>,
        broken_by_code: BTreeMap<String, ChromeHealth>,
    ) -> Self {
        Self {
            entries,
            broken_by_code,
        }
    }

    /// Published entries of one type.
    fn published(&self, chrome_type: ChromeType) -> Vec<&ChromeRegistryEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.is_published() && entry.chrome_type() == Some(chrome_type))
            .collect()
    }
}

/// `ChromeSelectionOverride` (the runtime body).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChromeSelectionOverride {
    /// `headerMode`.
    pub header_mode: Option<ChromeMode>,
    /// `headerChromeCode`.
    pub header_chrome_code: Option<String>,
    /// `footerMode`.
    pub footer_mode: Option<ChromeMode>,
    /// `footerChromeCode`.
    pub footer_chrome_code: Option<String>,
}

impl ChromeSelectionOverride {
    /// Reads the override from a JSON object (`chromeOverride`).
    #[must_use]
    pub fn from_json(value: &Value) -> Self {
        let mode = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(ChromeMode::from_wire)
        };
        let code = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        Self {
            header_mode: mode("headerMode"),
            header_chrome_code: code("headerChromeCode"),
            footer_mode: mode("footerMode"),
            footer_chrome_code: code("footerChromeCode"),
        }
    }

    /// The mode a type resolves with, honouring the override.
    fn mode(
        self: &ChromeSelectionOverride,
        chrome_type: ChromeType,
        spec: &ChromeSelection,
    ) -> ChromeMode {
        match chrome_type {
            ChromeType::Header => self.header_mode.unwrap_or(spec.header_mode),
            ChromeType::Footer => self.footer_mode.unwrap_or(spec.footer_mode),
        }
    }

    /// The code a type resolves with, honouring the override.
    fn code<'a>(&'a self, chrome_type: ChromeType, spec: &'a ChromeSelection) -> Option<&'a str> {
        match chrome_type {
            ChromeType::Header => self
                .header_chrome_code
                .as_deref()
                .or(spec.header_chrome_code.as_deref()),
            ChromeType::Footer => self
                .footer_chrome_code
                .as_deref()
                .or(spec.footer_chrome_code.as_deref()),
        }
    }
}

/// The result of `resolveChrome`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedChrome {
    /// Resolved header chrome.
    pub header: Option<ChromeRegistryEntry>,
    /// Resolved footer chrome.
    pub footer: Option<ChromeRegistryEntry>,
    /// Header scope (null for inline chrome).
    pub header_scope: Option<ChromeScope>,
    /// Footer scope (null for inline chrome).
    pub footer_scope: Option<ChromeScope>,
}

impl ResolvedChrome {
    /// The entry of one type.
    #[must_use]
    pub fn entry(&self, chrome_type: ChromeType) -> Option<&ChromeRegistryEntry> {
        match chrome_type {
            ChromeType::Header => self.header.as_ref(),
            ChromeType::Footer => self.footer.as_ref(),
        }
    }

    /// `headerChrome` verified-hash descriptor.
    #[must_use]
    pub fn header_descriptor(&self) -> Option<String> {
        self.header.as_ref().map(ChromeRegistryEntry::descriptor)
    }

    /// `footerChrome` verified-hash descriptor.
    #[must_use]
    pub fn footer_descriptor(&self) -> Option<String> {
        self.footer.as_ref().map(ChromeRegistryEntry::descriptor)
    }

    /// The header document as the wire `resolvedHeaderChrome`.
    #[must_use]
    pub fn header_json(&self) -> Value {
        self.header
            .as_ref()
            .map_or(Value::Null, |entry| entry.spec.clone())
    }

    /// The footer document as the wire `resolvedFooterChrome`.
    #[must_use]
    pub fn footer_json(&self) -> Value {
        self.footer
            .as_ref()
            .map_or(Value::Null, |entry| entry.spec.clone())
    }
}

/// `findChromeEntry` (without `NONE`, which the caller handles).
fn find_chrome_entry(
    state: &ChromeRegistryState,
    chrome_type: ChromeType,
    mode: ChromeMode,
    code: Option<&str>,
    default_scope: ChromeScope,
) -> Option<ChromeRegistryEntry> {
    let published = state.published(chrome_type);
    match mode {
        ChromeMode::SpecificChromeCode => {
            let code = code?;
            if default_scope == ChromeScope::Merchant {
                if let Some(entry) = published
                    .iter()
                    .find(|entry| entry.scope == ChromeScope::Merchant && entry.code() == code)
                {
                    return Some((*entry).clone());
                }
            }
            published
                .iter()
                .find(|entry| entry.scope == ChromeScope::Platform && entry.code() == code)
                .map(|entry| (*entry).clone())
        }
        ChromeMode::GlobalDefault => {
            if default_scope == ChromeScope::Merchant {
                if let Some(entry) = published.iter().find(|entry| {
                    entry.scope == ChromeScope::Merchant && entry.is_default_for_merchant
                }) {
                    return Some((*entry).clone());
                }
            }
            published
                .iter()
                .find(|entry| entry.scope == ChromeScope::Platform && entry.is_default_global)
                .map(|entry| (*entry).clone())
        }
        _ => None,
    }
}

/// `inlineChrome` (the report's `page_layout.inline_<type>_spec`).
#[must_use]
pub fn inline_chrome(spec: &ReportSpec, chrome_type: ChromeType) -> Option<Value> {
    let layout = spec.page_layout()?;
    let template = layout.get(match chrome_type {
        ChromeType::Header => "inline_header_spec",
        ChromeType::Footer => "inline_footer_spec",
    })?;
    if !template.is_object() {
        return None;
    }
    let i18n = spec
        .extra
        .get("i18n")
        .cloned()
        .unwrap_or_else(|| json!({ "default_locale": "en", "locales": {} }));
    let default_locale = i18n
        .get("default_locale")
        .and_then(Value::as_str)
        .unwrap_or("en")
        .to_owned();
    Some(json!({
        "spec_kind": "REPORT_CHROME",
        "spec_version": crate::version::REPORT_CHROME_SPEC_VERSION,
        "chrome": {
            "code": format!("inline-{}", chrome_type.label()),
            "name": format!("Inline {}", if chrome_type == ChromeType::Header { "Header" } else { "Footer" }),
            "chrome_type": chrome_type.as_str(),
            "height_mm": 22,
            "show_on_first_page": true,
            "border_style": "NONE",
        },
        "required_assets": [],
        "i18n": {
            "default_locale": default_locale,
            "locales": i18n.get("locales").cloned().unwrap_or_else(|| json!({})),
        },
        "template": template.clone(),
    }))
}

fn inline_entry(spec: &ReportSpec, chrome_type: ChromeType) -> Option<ChromeRegistryEntry> {
    let document = inline_chrome(spec, chrome_type)?;
    Some(ChromeRegistryEntry {
        spec: document,
        scope: ChromeScope::Platform,
        is_default_global: false,
        is_default_for_merchant: false,
        merchant_id: None,
        status: "PUBLISHED".to_owned(),
        version: None,
        asset_bundle_id: None,
    })
}

/// `resolveChrome`: the report selection overridden by the runtime body.
#[must_use]
pub fn resolve_chrome(
    spec: &ReportSpec,
    state: &ChromeRegistryState,
    override_selection: Option<&ChromeSelectionOverride>,
    default_scope: ChromeScope,
) -> ResolvedChrome {
    let selection = spec.chrome_selection();
    let override_selection = override_selection.cloned().unwrap_or_default();
    let resolve = |chrome_type: ChromeType| -> (Option<ChromeRegistryEntry>, Option<ChromeScope>) {
        let (_mode, code) = chrome_type.selection(&selection);
        let mode = override_selection.mode(chrome_type, &selection);
        let code = override_selection.code(chrome_type, &selection).or(code);
        if mode == ChromeMode::InlineSpec {
            return (inline_entry(spec, chrome_type), None);
        }
        let entry = find_chrome_entry(state, chrome_type, mode, code, default_scope);
        let scope = entry.as_ref().map(|entry| entry.scope);
        (entry, scope)
    };
    let (header, header_scope) = resolve(ChromeType::Header);
    let (footer, footer_scope) = resolve(ChromeType::Footer);
    ResolvedChrome {
        header,
        footer,
        header_scope,
        footer_scope,
    }
}

/// A chrome dependency problem (`ready: false`), or readiness.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChromeDependency {
    /// `ready`.
    pub ready: bool,
    /// The stable API reason code.
    pub reason_code: Option<String>,
    /// The message.
    pub message: Option<String>,
    /// The broken chrome code, when one exists.
    pub broken_chrome_code: Option<String>,
}

impl ChromeDependency {
    /// Ready.
    #[must_use]
    pub fn ready() -> Self {
        Self {
            ready: true,
            ..Self::default()
        }
    }

    /// Not ready with a reason.
    #[must_use]
    pub fn blocked(
        reason_code: impl Into<String>,
        message: impl Into<String>,
        broken_chrome_code: Option<String>,
    ) -> Self {
        Self {
            ready: false,
            reason_code: Some(reason_code.into()),
            message: Some(message.into()),
            broken_chrome_code,
        }
    }

    /// The wire dependancy block.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "ready": self.ready,
            "reasonCode": self.reason_code,
            "message": self.message,
            "brokenChromeCode": self.broken_chrome_code,
        })
    }
}

fn dependency_check(
    state: &ChromeRegistryState,
    chrome_type: ChromeType,
    mode: ChromeMode,
    code: Option<&str>,
    default_scope: ChromeScope,
    merchant_default_first: bool,
) -> Option<ChromeDependency> {
    if mode == ChromeMode::None || mode == ChromeMode::InlineSpec {
        return None;
    }
    let published = state.published(chrome_type);
    if mode == ChromeMode::SpecificChromeCode {
        let Some(code) = code else {
            return Some(ChromeDependency::blocked(
                "REPORT_CHROME_NOT_FOUND",
                format!("{} chrome code is missing.", chrome_type.as_str()),
                None,
            ));
        };
        let found = if default_scope == ChromeScope::Merchant && merchant_default_first {
            published
                .iter()
                .find(|entry| entry.scope == ChromeScope::Merchant && entry.code() == code)
                .or_else(|| {
                    published
                        .iter()
                        .find(|entry| entry.scope == ChromeScope::Platform && entry.code() == code)
                })
        } else {
            published
                .iter()
                .find(|entry| entry.scope == ChromeScope::Platform && entry.code() == code)
        };
        if found.is_some() {
            return None;
        }
        let broken = state.broken_by_code.get(code);
        return Some(ChromeDependency::blocked(
            if broken.is_some() {
                "REPORT_CHROME_NEEDS_MIGRATION"
            } else {
                "REPORT_CHROME_NOT_FOUND"
            },
            if broken.is_some() {
                format!(
                    "The {} chrome \"{code}\" needs migration.",
                    chrome_type.label()
                )
            } else {
                format!(
                    "The {} chrome \"{code}\" is not published.",
                    chrome_type.label()
                )
            },
            Some(code.to_owned()),
        ));
    }
    // GLOBAL_DEFAULT
    if default_scope == ChromeScope::Merchant
        && published
            .iter()
            .any(|entry| entry.scope == ChromeScope::Merchant && entry.is_default_for_merchant)
    {
        return None;
    }
    if published
        .iter()
        .any(|entry| entry.scope == ChromeScope::Platform && entry.is_default_global)
    {
        return None;
    }
    let broken_default = state.broken_by_code.values().find(|health| {
        health.chrome_type == Some(chrome_type)
            && (health.is_default_global
                || (default_scope == ChromeScope::Merchant && health.is_default_for_merchant))
    });
    Some(ChromeDependency::blocked(
        if broken_default.is_some() {
            "REPORT_CHROME_NEEDS_MIGRATION"
        } else {
            "REPORT_CHROME_DEFAULT_MISSING"
        },
        if broken_default.is_some() {
            format!(
                "The default {} chrome needs migration.",
                chrome_type.label()
            )
        } else {
            format!(
                "No published default {} chrome is configured.",
                chrome_type.label()
            )
        },
        broken_default.map(|health| health.code.clone()),
    ))
}

/// `reportChromeDependency`. `report_incompatible` is the stored-report compatibility failure
/// (`reasonCode`, `message`), which wins over any chrome check exactly like TS.
#[must_use]
pub fn report_chrome_dependency(
    spec: &ReportSpec,
    state: &ChromeRegistryState,
    default_scope: ChromeScope,
    report_incompatible: Option<(&str, &str)>,
) -> ChromeDependency {
    if let Some((reason_code, message)) = report_incompatible {
        return ChromeDependency::blocked(reason_code, message, None);
    }
    let selection = spec.chrome_selection();
    for (chrome_type, mode, code) in [
        (
            ChromeType::Header,
            selection.header_mode,
            selection.header_chrome_code.as_deref(),
        ),
        (
            ChromeType::Footer,
            selection.footer_mode,
            selection.footer_chrome_code.as_deref(),
        ),
    ] {
        if let Some(dependency) =
            dependency_check(state, chrome_type, mode, code, default_scope, true)
        {
            return dependency;
        }
    }
    ChromeDependency::ready()
}

/// `chromeOverrideDependency` (runtime chrome selection).
#[must_use]
pub fn chrome_override_dependency(
    state: &ChromeRegistryState,
    selection: &ChromeSelectionOverride,
) -> ChromeDependency {
    for (chrome_type, mode, code) in [
        (
            ChromeType::Header,
            selection.header_mode,
            selection.header_chrome_code.as_deref(),
        ),
        (
            ChromeType::Footer,
            selection.footer_mode,
            selection.footer_chrome_code.as_deref(),
        ),
    ] {
        let Some(mode) = mode else {
            continue;
        };
        if let Some(dependency) =
            dependency_check(state, chrome_type, mode, code, ChromeScope::Platform, false)
        {
            return dependency;
        }
    }
    ChromeDependency::ready()
}

/// `assertNoChromeAssetKeyCollision`: report and header/footer asset keys must be disjoint.
///
/// Returns the colliding keys in first-seen order (the TS `Set`).
#[must_use]
pub fn chrome_asset_key_collisions(
    spec: &ReportSpec,
    entries: &[Option<&ChromeRegistryEntry>],
) -> Vec<String> {
    let mut report_keys: BTreeSet<String> = spec
        .required_assets()
        .into_iter()
        .map(|asset| asset.asset_key)
        .collect();
    let mut chrome_keys: BTreeSet<String> = BTreeSet::new();
    let mut collisions: Vec<String> = Vec::new();
    for entry in entries.iter().flatten() {
        for asset in entry.required_assets() {
            if report_keys.contains(&asset.asset_key) || chrome_keys.contains(&asset.asset_key) {
                if !collisions.contains(&asset.asset_key) {
                    collisions.push(asset.asset_key.clone());
                }
            }
            // The TS `Set` also keeps the key so a repeat within the chrome documents collides.
            report_keys.insert(asset.asset_key.clone());
            chrome_keys.insert(asset.asset_key);
        }
    }
    collisions
}

// ---------------------------------------------------------------------------------------------
// Chrome document validation
// ---------------------------------------------------------------------------------------------

/// The Zod issues of `ReportChromeSpecSchema` plus its applied defaults, in the TS issue shape.
///
/// `spec` is normalised in place (defaults are written exactly as zod writes them) and the returned
/// values are `{path, code, message}` objects for `400 SCHEMA_VALIDATION_ERROR`.
#[allow(clippy::collapsible_if, clippy::too_many_lines)]
pub fn normalize_chrome_spec(spec: &mut Value) -> Vec<Value> {
    let mut issues = Vec::new();
    let Value::Object(root) = spec else {
        return vec![issue("", "invalid_type", "Invalid input: expected object")];
    };
    match root.get("spec_kind").and_then(Value::as_str) {
        Some("REPORT_CHROME") => {}
        Some(other) => issues.push(issue(
            "spec_kind",
            "invalid_value",
            format!("Invalid literal value: expected \"REPORT_CHROME\", received \"{other}\""),
        )),
        None => issues.push(issue("spec_kind", "invalid_type", "Required")),
    }
    match root.get("spec_version").and_then(Value::as_str) {
        Some(crate::version::REPORT_CHROME_SPEC_VERSION) => {}
        Some(other) => issues.push(issue(
            "spec_version",
            "invalid_value",
            format!(
                "Invalid literal value: expected \"{}\", received \"{other}\"",
                crate::version::REPORT_CHROME_SPEC_VERSION
            ),
        )),
        None => issues.push(issue("spec_version", "invalid_type", "Required")),
    }
    let Some(chrome) = ensure_object(root, "chrome") else {
        issues.push(issue("chrome", "invalid_type", "Required"));
        return issues;
    };
    match chrome.get("code").and_then(Value::as_str) {
        Some(code) if is_kebab_code(code) => {}
        Some(_) => issues.push(issue(
            "chrome.code",
            "invalid_format",
            "Must be kebab-case, 3-64 characters, e.g. cbl-official-header-v1",
        )),
        None => issues.push(issue("chrome.code", "invalid_type", "Required")),
    }
    match chrome.get("name").and_then(Value::as_str) {
        Some(name) if (3..=120).contains(&name.chars().count()) => {}
        Some(_) => issues.push(issue(
            "chrome.name",
            "too_small",
            "Name must be 3-120 characters",
        )),
        None => issues.push(issue("chrome.name", "invalid_type", "Required")),
    }
    if !matches!(
        chrome.get("chrome_type").and_then(Value::as_str),
        Some("HEADER" | "FOOTER")
    ) {
        issues.push(issue(
            "chrome.chrome_type",
            "invalid_value",
            "Invalid enum value; expected HEADER or FOOTER",
        ));
    }
    if let Some(description) = chrome.get("description") {
        match description.as_str() {
            Some(text) if text.chars().count() <= 500 => {}
            _ => issues.push(issue(
                "chrome.description",
                "too_big",
                "Description must be at most 500 characters",
            )),
        }
    }
    chrome.entry("height_mm").or_insert(json!(22.0));
    if number_between(chrome.get("height_mm"), 8.0, 45.0).is_none() {
        issues.push(issue(
            "chrome.height_mm",
            "too_big",
            "Height must be between 8 and 45 mm",
        ));
    }
    chrome
        .entry("show_on_first_page")
        .or_insert(Value::Bool(true));
    if !chrome
        .get("show_on_first_page")
        .is_some_and(Value::is_boolean)
    {
        issues.push(issue(
            "chrome.show_on_first_page",
            "invalid_type",
            "Expected boolean",
        ));
    }
    chrome.entry("border_style").or_insert(json!("THIN_RULE"));
    if !matches!(
        chrome.get("border_style").and_then(Value::as_str),
        Some("NONE" | "THIN_RULE" | "DOUBLE_BANK_RULE" | "ACCENT_BAND")
    ) {
        issues.push(issue(
            "chrome.border_style",
            "invalid_value",
            "Invalid border style",
        ));
    }
    if let Some(band) = chrome.get_mut("accent_band") {
        if let Some(object) = band.as_object_mut() {
            object.entry("position").or_insert(json!("BOTTOM"));
            object.entry("height_mm").or_insert(json!(1.4));
            object.entry("radius_mm").or_insert(json!(0));
            if !matches!(
                object.get("position").and_then(Value::as_str),
                Some("TOP" | "BOTTOM")
            ) {
                issues.push(issue(
                    "chrome.accent_band.position",
                    "invalid_value",
                    "Accent band position must be TOP or BOTTOM",
                ));
            }
            if number_between(object.get("height_mm"), 0.5, 6.0).is_none() {
                issues.push(issue(
                    "chrome.accent_band.height_mm",
                    "too_big",
                    "Accent band height must be 0.5-6 mm",
                ));
            }
            if number_between(object.get("radius_mm"), 0.0, 3.0).is_none() {
                issues.push(issue(
                    "chrome.accent_band.radius_mm",
                    "too_big",
                    "Accent band radius must be 0-3 mm",
                ));
            }
            match object.get_mut("segments") {
                Some(Value::Array(segments)) => {
                    if !(2..=6).contains(&segments.len()) {
                        issues.push(issue(
                            "chrome.accent_band.segments",
                            "too_small",
                            "Accent band needs 2-6 segments",
                        ));
                    }
                    for segment in segments {
                        let Some(segment) = segment.as_object() else {
                            issues.push(issue(
                                "chrome.accent_band.segments",
                                "invalid_type",
                                "Expected object",
                            ));
                            continue;
                        };
                        if !segment
                            .get("color")
                            .and_then(Value::as_str)
                            .is_some_and(hex_colour)
                        {
                            issues.push(issue(
                                "chrome.accent_band.segments",
                                "invalid_format",
                                "Accent band colors must be #RRGGBB",
                            ));
                        }
                        if number_between(segment.get("width_percent"), 1.0, 100.0).is_none() {
                            issues.push(issue(
                                "chrome.accent_band.segments",
                                "too_big",
                                "Segment width must be 1-100 percent",
                            ));
                        }
                    }
                }
                Some(_) => issues.push(issue(
                    "chrome.accent_band.segments",
                    "invalid_type",
                    "Expected array",
                )),
                None => issues.push(issue(
                    "chrome.accent_band.segments",
                    "invalid_type",
                    "Required",
                )),
            }
        } else {
            issues.push(issue(
                "chrome.accent_band",
                "invalid_type",
                "Expected object",
            ));
        }
    }
    root.entry("required_assets").or_insert(json!([]));
    if let Some(Value::Array(assets)) = root.get_mut("required_assets") {
        if assets.len() > 10 {
            issues.push(issue(
                "required_assets",
                "too_big",
                "At most 10 required assets are allowed",
            ));
        }
        for asset in assets {
            let Some(asset) = asset.as_object_mut() else {
                issues.push(issue("required_assets", "invalid_type", "Expected object"));
                continue;
            };
            if !asset
                .get("asset_key")
                .and_then(Value::as_str)
                .is_some_and(valid_asset_token)
            {
                issues.push(issue(
                    "required_assets.asset_key",
                    "invalid_format",
                    "Asset key must match ^[a-zA-Z0-9_-]+$",
                ));
            }
            if !asset
                .get("file_name")
                .and_then(Value::as_str)
                .is_some_and(valid_file_name)
            {
                issues.push(issue(
                    "required_assets.file_name",
                    "invalid_format",
                    "File name must match ^[a-zA-Z0-9._-]+$",
                ));
            }
            if !asset
                .get("mime_type")
                .and_then(Value::as_str)
                .is_some_and(|mime| CHROME_IMAGE_MIME_TYPES.contains(&mime))
            {
                issues.push(issue(
                    "required_assets.mime_type",
                    "invalid_value",
                    "Unsupported image MIME type",
                ));
            }
            if asset
                .get("alt_i18n_key")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                issues.push(issue(
                    "required_assets.alt_i18n_key",
                    "invalid_type",
                    "Required",
                ));
            }
            for (member, max) in [("max_width_mm", 180.0), ("max_height_mm", 40.0)] {
                if let Some(value) = asset.get(member) {
                    if number_between(Some(value), 2.0, max).is_none() {
                        issues.push(issue(
                            format!("required_assets.{member}"),
                            "too_big",
                            "Asset dimension is out of range",
                        ));
                    }
                }
            }
        }
    }
    let Some(i18n) = ensure_object(root, "i18n") else {
        issues.push(issue("i18n", "invalid_type", "Required"));
        return issues;
    };
    i18n.entry("default_locale").or_insert(json!("en"));
    let has_both = i18n
        .get("locales")
        .and_then(Value::as_object)
        .is_some_and(|locales| locales.contains_key("en") && locales.contains_key("ar"));
    if !has_both {
        issues.push(issue(
            "i18n.locales",
            "custom",
            "i18n.locales MUST include both 'en' (English) and 'ar' (Arabic) translation dictionaries by default.",
        ));
    }
    let Some(template) = ensure_object(root, "template") else {
        issues.push(issue("template", "invalid_type", "Required"));
        return issues;
    };
    match template.get("html").and_then(Value::as_str) {
        Some(html) if !html.is_empty() && html.chars().count() <= 20_000 => {}
        Some(_) => issues.push(issue(
            "template.html",
            "too_big",
            "HTML must be 1-20,000 characters",
        )),
        None => issues.push(issue("template.html", "invalid_type", "Required")),
    }
    template.entry("scoped_css").or_insert(json!(""));
    if !template.get("scoped_css").is_some_and(Value::is_string) {
        issues.push(issue(
            "template.scoped_css",
            "invalid_type",
            "Expected string",
        ));
    }
    if template
        .get("scoped_css")
        .and_then(Value::as_str)
        .is_some_and(|css| css.chars().count() > 15_000)
    {
        issues.push(issue(
            "template.scoped_css",
            "too_big",
            "Scoped CSS must be at most 15,000 characters",
        ));
    }
    template.entry("used_variables").or_insert(json!([]));
    if let Some(Value::Array(variables)) = template.get_mut("used_variables") {
        for variable in variables {
            if !variable
                .as_str()
                .is_some_and(|value| CHROME_VARIABLES.contains(&value))
            {
                issues.push(issue(
                    "template.used_variables",
                    "invalid_value",
                    "Unknown chrome variable",
                ));
            }
        }
    } else {
        issues.push(issue(
            "template.used_variables",
            "invalid_type",
            "Expected array",
        ));
    }
    issues
}

fn issue(path: impl Into<String>, code: &str, message: impl Into<String>) -> Value {
    let path = path.into();
    json!({
        "path": if path.is_empty() {
            Vec::<String>::new()
        } else {
            path.split('.').map(str::to_owned).collect::<Vec<String>>()
        },
        "code": code,
        "message": message.into(),
    })
}

fn ensure_object<'a>(
    root: &'a mut Map<String, Value>,
    key: &str,
) -> Option<&'a mut Map<String, Value>> {
    if !root.get(key).is_some_and(Value::is_object) {
        return None;
    }
    root.get_mut(key).and_then(Value::as_object_mut)
}

fn is_kebab_code(value: &str) -> bool {
    if !(3..=64).contains(&value.len()) {
        return false;
    }
    value.split('-').all(|segment| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
    })
}

fn number_between(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|number| *number >= min && *number <= max)
}

fn hex_colour(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value
            .chars()
            .skip(1)
            .all(|character| character.is_ascii_hexdigit())
}

fn valid_asset_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

fn valid_file_name(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
}

/// The chrome variables `ChromeVariableBindingSchema.options`.
pub const CHROME_VARIABLES: [&str; 20] = [
    "institutionName",
    "reportTitle",
    "reportSubtitle",
    "reportCode",
    "reportVersion",
    "generatedAtIso",
    "generatedAtFormatted",
    "actorName",
    "actorEmail",
    "actorRole",
    "selectedLocale",
    "merchantTradeName",
    "merchantLegalName",
    "merchantDisplayName",
    "periodSummary",
    "defaultCurrency",
    "classificationBadge",
    "verificationHashShort",
    "pageNumber",
    "totalPages",
];

/// The image MIME types a chrome asset may declare.
pub const CHROME_IMAGE_MIME_TYPES: [&str; 4] =
    ["image/png", "image/jpeg", "image/webp", "image/svg+xml"];

/// `verifyChrome`'s i18n and asset diagnostics (the HTML/CSS sanitizer lives in the host route,
/// which owns the parser). `files` are the extracted archive files by base name.
#[must_use]
pub fn chrome_verification_diagnostics(
    spec: &Value,
    files: &BTreeMap<String, Vec<u8>>,
) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    let locales = spec
        .get("i18n")
        .and_then(|i18n| i18n.get("locales"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut referenced: Vec<(String, String)> = Vec::new();
    if let Some(assets) = spec.get("required_assets").and_then(Value::as_array) {
        for (index, asset) in assets.iter().enumerate() {
            if let Some(key) = asset.get("alt_i18n_key").and_then(Value::as_str) {
                referenced.push((
                    key.to_owned(),
                    format!("required_assets[{index}].alt_i18n_key"),
                ));
            }
        }
    }
    if let Some(template) = spec
        .get("template")
        .and_then(|template| template.get("html"))
        .and_then(Value::as_str)
    {
        for key in html_template_tokens(template) {
            referenced.push((key, "template.html".to_owned()));
        }
    }
    for (key, path) in &referenced {
        for locale in locales.keys() {
            if translation_missing(&locales, locale, key) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        1,
                        format!("i18n.locales.{locale}[\"{key}\"]"),
                        "MISSING_I18N_KEY_FOR_LOCALE",
                        format!(
                            "Chrome translation key \"{key}\" (referenced at {path}) is missing or empty in locale \"{locale}\"."
                        ),
                    )
                    .with_hint(format!(
                        "Add a non-empty translation for \"{key}\" inside i18n.locales.{locale}."
                    )),
                );
            }
        }
    }
    if let Some(assets) = spec.get("required_assets").and_then(Value::as_array) {
        for (index, asset) in assets.iter().enumerate() {
            let path = format!(
                "required_assets[{index}]({})",
                asset
                    .get("asset_key")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            );
            let file_name = asset
                .get("file_name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if file_name.is_empty() {
                diagnostics.push(ReportDiagnostic::error(
                    1,
                    &path,
                    "SCHEMA_VALIDATION_ERROR",
                    "Required",
                ));
                continue;
            }
            if file_name.contains("..") || file_name.starts_with('/') || file_name.contains('\\') {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_ASSETS,
                        &path,
                        "ASSET_PATH_TRAVERSAL_DETECTED",
                        format!(
                            "Asset file name \"{file_name}\" contains forbidden path traversal characters."
                        ),
                    )
                    .with_hint("Use a flat file name such as 'logo.svg' or 'fee-schedule.json'."),
                );
                continue;
            }
            let found = files.get(file_name).or_else(|| {
                files
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(file_name))
                    .map(|(_, bytes)| bytes)
            });
            if found.is_none() {
                diagnostics.push(
                    ReportDiagnostic::error(
                        LAYER_ASSETS,
                        &path,
                        "REQUIRED_ASSET_MISSING_FROM_ZIP",
                        format!(
                            "Required asset \"{file_name}\" (key \"{}\") was not found in the uploaded .zip bundle. No readable zip entries were attached.",
                            asset.get("asset_key").and_then(Value::as_str).unwrap_or_default()
                        ),
                    )
                    .with_hint(format!(
                        "Include \"{file_name}\" in the partnered .zip archive and attach it to the Studio."
                    )),
                );
            }
        }
    }
    diagnostics
}

/// The `required_assets[]` of a chrome document as typed assets.
#[must_use]
pub fn chrome_required_assets(document: &Value) -> Vec<crate::spec::RequiredAsset> {
    document
        .get("required_assets")
        .and_then(Value::as_array)
        .map(|assets| {
            assets
                .iter()
                .filter_map(|asset| {
                    Some(crate::spec::RequiredAsset {
                        asset_key: asset.get("asset_key")?.as_str()?.to_owned(),
                        file_name: asset
                            .get("file_name")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        mime_type: asset
                            .get("mime_type")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        purpose: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// True when the chrome verification produced any error.
#[must_use]
pub fn chrome_has_errors(diagnostics: &[ReportDiagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

fn translation_missing(locales: &Map<String, Value>, locale: &str, key: &str) -> bool {
    locales
        .get(locale)
        .and_then(Value::as_object)
        .and_then(|dictionary| dictionary.get(key))
        .and_then(Value::as_str)
        .is_none_or(|value| value.trim().is_empty())
}

/// `{{$t.<key>}}` tokens of a chrome/report HTML template.
#[must_use]
pub fn html_template_tokens(template: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        if let Some(key) = after[..end].trim().strip_prefix("$t.") {
            tokens.push(key.trim().to_owned());
        }
        rest = &after[end + 2..];
    }
    tokens
}

/// Records the structural version used by the chrome layer (keeps the import meaningful).
const _CHROME_LAYER: u8 = LAYER_STRUCTURE;

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        code: &str,
        chrome_type: &str,
        scope: ChromeScope,
        version: i32,
    ) -> ChromeRegistryEntry {
        ChromeRegistryEntry {
            spec: json!({
                "spec_kind": "REPORT_CHROME",
                "spec_version": "1.0",
                "chrome": {
                    "code": code,
                    "name": format!("{code} name"),
                    "chrome_type": chrome_type,
                },
                "required_assets": [],
                "i18n": {"default_locale": "en", "locales": {"en": {}, "ar": {}}},
                "template": {"html": "<div></div>", "scoped_css": ""},
            }),
            scope,
            is_default_global: false,
            is_default_for_merchant: false,
            merchant_id: None,
            status: "PUBLISHED".to_owned(),
            version: Some(version),
            asset_bundle_id: None,
        }
    }

    fn spec_with_layout(value: Value) -> ReportSpec {
        serde_json::from_value(value).expect("spec")
    }

    fn base_spec() -> ReportSpec {
        spec_with_layout(json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "spec_version": "1.0",
            "report": {"code": "demo-report", "category": "FINANCE_LEDGER"},
            "page_layout": {
                "header_mode": "GLOBAL_DEFAULT",
                "footer_mode": "GLOBAL_DEFAULT",
            },
            "required_assets": [],
            "datasets": [],
            "sections": [],
            "i18n": {"default_locale": "en", "locales": {"en": {}, "ar": {}}},
        }))
    }

    #[test]
    fn global_default_prefers_the_merchant_default_then_the_platform_default() {
        let mut platform = entry("platform-header", "HEADER", ChromeScope::Platform, 1);
        platform.is_default_global = true;
        let mut merchant = entry("merchant-header", "HEADER", ChromeScope::Merchant, 2);
        merchant.is_default_for_merchant = true;
        let state = ChromeRegistryState::new(vec![platform, merchant], BTreeMap::new());
        let spec = base_spec();

        let merchant_resolved = resolve_chrome(&spec, &state, None, ChromeScope::Merchant);
        assert_eq!(
            merchant_resolved.header.as_ref().map(|e| e.code()),
            Some("merchant-header")
        );
        assert_eq!(merchant_resolved.header_scope, Some(ChromeScope::Merchant));

        let platform_resolved = resolve_chrome(&spec, &state, None, ChromeScope::Platform);
        assert_eq!(
            platform_resolved.header.as_ref().map(|e| e.code()),
            Some("platform-header")
        );
        assert_eq!(
            platform_resolved.header_descriptor().as_deref(),
            Some("platform-header@PLATFORM#v1")
        );
    }

    #[test]
    fn specific_code_falls_back_to_platform_only_outside_merchant_scope() {
        let merchant = entry("shared-header", "HEADER", ChromeScope::Merchant, 4);
        let platform = entry("shared-header", "HEADER", ChromeScope::Platform, 7);
        let state = ChromeRegistryState::new(vec![merchant, platform], BTreeMap::new());
        let spec = spec_with_layout(json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "report": {"code": "demo-report"},
            "page_layout": {
                "header_mode": "SPECIFIC_CHROME_CODE",
                "header_chrome_code": "shared-header",
                "footer_mode": "NONE",
            },
        }));

        let merchant_resolved = resolve_chrome(&spec, &state, None, ChromeScope::Merchant);
        assert_eq!(
            merchant_resolved.header.as_ref().and_then(|e| e.version),
            Some(4)
        );
        let platform_resolved = resolve_chrome(&spec, &state, None, ChromeScope::Platform);
        assert_eq!(
            platform_resolved.header.as_ref().and_then(|e| e.version),
            Some(7)
        );
        assert!(platform_resolved.footer.is_none());
    }

    #[test]
    fn runtime_override_wins_and_inline_specs_synthesize_chrome() {
        let mut platform = entry("default-footer", "FOOTER", ChromeScope::Platform, 1);
        platform.is_default_global = true;
        let state = ChromeRegistryState::new(vec![platform], BTreeMap::new());
        let spec = spec_with_layout(json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "report": {"code": "demo-report"},
            "page_layout": {
                "header_mode": "INLINE_SPEC",
                "inline_header_spec": {"html": "<div>inline</div>", "scoped_css": ""},
                "footer_mode": "NONE",
            },
            "i18n": {"default_locale": "ar", "locales": {"en": {"k": "v"}, "ar": {"k": "س"}}},
        }));
        let override_selection = ChromeSelectionOverride::from_json(&json!({
            "footerMode": "GLOBAL_DEFAULT",
        }));
        let resolved = resolve_chrome(
            &spec,
            &state,
            Some(&override_selection),
            ChromeScope::Platform,
        );
        let header = resolved.header.as_ref().expect("inline header");
        assert_eq!(header.code(), "inline-header");
        assert_eq!(header.spec["i18n"]["default_locale"], "ar");
        assert!(resolved.header_scope.is_none());
        assert_eq!(
            resolved.footer.as_ref().map(|e| e.code()),
            Some("default-footer")
        );
    }

    #[test]
    fn dependencies_report_the_ts_reason_codes() {
        let state = ChromeRegistryState::new(vec![], BTreeMap::new());
        let spec = base_spec();
        let missing = report_chrome_dependency(&spec, &state, ChromeScope::Platform, None);
        assert!(!missing.ready);
        assert_eq!(
            missing.reason_code.as_deref(),
            Some("REPORT_CHROME_DEFAULT_MISSING")
        );

        let mut broken = BTreeMap::new();
        broken.insert(
            "broken-header".to_owned(),
            ChromeHealth {
                code: "broken-header".to_owned(),
                chrome_type: Some(ChromeType::Header),
                is_default_global: true,
                is_default_for_merchant: false,
                status: "PUBLISHED".to_owned(),
                reason_code: Some("NEEDS_MIGRATION".to_owned()),
            },
        );
        let state = ChromeRegistryState::new(vec![], broken);
        let dependency = report_chrome_dependency(&spec, &state, ChromeScope::Platform, None);
        assert_eq!(
            dependency.reason_code.as_deref(),
            Some("REPORT_CHROME_NEEDS_MIGRATION")
        );
        assert_eq!(
            dependency.broken_chrome_code.as_deref(),
            Some("broken-header")
        );

        let overridden = ChromeSelectionOverride::from_json(&json!({
            "headerMode": "SPECIFIC_CHROME_CODE",
            "headerChromeCode": "nope",
        }));
        let dependency = chrome_override_dependency(&state, &overridden);
        assert_eq!(
            dependency.reason_code.as_deref(),
            Some("REPORT_CHROME_NOT_FOUND")
        );
    }

    #[test]
    fn asset_key_collisions_are_reported_once() {
        let spec = spec_with_layout(json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "report": {"code": "demo-report"},
            "required_assets": [
                {"asset_key": "logo", "file_name": "logo.png", "mime_type": "image/png"},
                {"asset_key": "data", "file_name": "data.csv", "mime_type": "text/csv"}
            ],
        }));
        let mut header = entry("h", "HEADER", ChromeScope::Platform, 1);
        header.spec["required_assets"] = json!([
            {"asset_key": "logo", "file_name": "logo.png", "mime_type": "image/png"}
        ]);
        let mut footer = entry("f", "FOOTER", ChromeScope::Platform, 1);
        footer.spec["required_assets"] = json!([
            {"asset_key": "logo", "file_name": "logo.png", "mime_type": "image/png"}
        ]);
        let collisions = chrome_asset_key_collisions(&spec, &[Some(&header), Some(&footer)]);
        assert_eq!(collisions, vec!["logo".to_owned()]);
    }

    #[test]
    fn chrome_schema_defaults_and_issue_shapes_match_zod() {
        let mut document = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": "1.0",
            "chrome": {
                "code": "cbl-header-v1",
                "name": "Header",
                "chrome_type": "HEADER"
            },
            "required_assets": [],
            "i18n": {"default_locale": "en", "locales": {"en": {"k": "v"}, "ar": {"k": "س"}}},
            "template": {"html": "<div></div>"}
        });
        let issues = normalize_chrome_spec(&mut document);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(document["chrome"]["height_mm"], 22.0);
        assert_eq!(document["chrome"]["show_on_first_page"], true);
        assert_eq!(document["chrome"]["border_style"], "THIN_RULE");
        assert_eq!(document["template"]["scoped_css"], "");

        let mut bad = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": "1.0",
            "chrome": {"code": "Not Kebab", "name": "x", "chrome_type": "SIDEWAYS"},
            "i18n": {"locales": {"en": {}}},
            "template": {}
        });
        let issues = normalize_chrome_spec(&mut bad);
        let codes: Vec<&str> = issues
            .iter()
            .filter_map(|issue| issue.get("code").and_then(Value::as_str))
            .collect();
        assert!(codes.contains(&"invalid_format"));
        assert!(codes.contains(&"invalid_value"));
        assert!(codes.contains(&"custom"));
        assert_eq!(issues[0]["path"], json!(["chrome", "code"]));
    }

    #[test]
    fn chrome_i18n_and_asset_diagnostics_are_reported() {
        let document = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": "1.0",
            "chrome": {"code": "cbl-header-v1", "name": "Header", "chrome_type": "HEADER"},
            "required_assets": [
                {"asset_key": "logo", "file_name": "logo.png", "mime_type": "image/png", "alt_i18n_key": "logo.alt"}
            ],
            "i18n": {"default_locale": "en", "locales": {"en": {"logo.alt": "Logo"}, "ar": {}}},
            "template": {"html": "<div>{{$t.header.title}}</div>"}
        });
        let diagnostics = chrome_verification_diagnostics(&document, &BTreeMap::new());
        let codes: Vec<&str> = diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"MISSING_I18N_KEY_FOR_LOCALE"));
        assert!(codes.contains(&"REQUIRED_ASSET_MISSING_FROM_ZIP"));
        assert!(chrome_has_errors(&diagnostics));

        let mut files = BTreeMap::new();
        files.insert("logo.png".to_owned(), vec![0x89, 0x50, 0x4e, 0x47]);
        let diagnostics = chrome_verification_diagnostics(&document, &files);
        assert!(!diagnostics
            .iter()
            .any(|d| d.code == "REQUIRED_ASSET_MISSING_FROM_ZIP"));
    }
}
