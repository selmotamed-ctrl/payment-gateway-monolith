//! The in-memory chronological graph.
//!
//! Port of `core-back/prisma/syntheticSeeder/dataset.ts` (56 collections) with a typed row value:
//!
//! * [`Field::Decimal`] keeps money exact from generation to `sqlx` binding;
//! * [`Field::Time`] / [`Field::Date`] keep `chrono` values instead of round-tripping through
//!   RFC-3339 text;
//! * [`Field::Json`] is only used for real `jsonb` columns;
//! * [`Field::TextArray`] / [`Field::Bytes`] cover `text[]` and `bytea`.
//!
//! Rows use the same camelCase keys as the TypeScript dataset. The bulk writer owns the
//! camelCase → snake_case column map; nothing else in the module depends on physical names.

/// Pushes a row after evaluating it, so building a row may borrow the context freely.
///
/// A direct `ctx.dataset.users.push(Row::new().set("id", ctx.next_id(...)?))` borrows the context
/// twice (the receiver field and the whole-context id factory). The macro evaluates the row in its
/// own statement first, then moves it into the target collection.
#[macro_export]
macro_rules! push_row {
    ($target:expr, $row:expr $(,)?) => {{
        let __row = $row;
        $target.push(__row);
    }};
}

use std::collections::{BTreeMap, BTreeSet};

use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use serde_json::Value;

/// One typed column value.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    Null,
    Text(String),
    Bool(bool),
    Int(i64),
    Decimal(Decimal),
    Time(NaiveDateTime),
    Date(NaiveDate),
    Json(Value),
    TextArray(Vec<String>),
    Bytes(Vec<u8>),
}

impl From<&str> for Field {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

impl From<String> for Field {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&String> for Field {
    fn from(value: &String) -> Self {
        Self::Text(value.clone())
    }
}

impl From<bool> for Field {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i32> for Field {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<i64> for Field {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<usize> for Field {
    fn from(value: usize) -> Self {
        Self::Int(value as i64)
    }
}

impl From<Decimal> for Field {
    fn from(value: Decimal) -> Self {
        Self::Decimal(value)
    }
}

impl From<NaiveDateTime> for Field {
    fn from(value: NaiveDateTime) -> Self {
        Self::Time(value)
    }
}

impl From<NaiveDate> for Field {
    fn from(value: NaiveDate) -> Self {
        Self::Date(value)
    }
}

impl From<Value> for Field {
    fn from(value: Value) -> Self {
        Self::Json(value)
    }
}

impl From<Vec<String>> for Field {
    fn from(value: Vec<String>) -> Self {
        Self::TextArray(value)
    }
}

impl From<Vec<u8>> for Field {
    fn from(value: Vec<u8>) -> Self {
        Self::Bytes(value)
    }
}

impl<T: Into<Field>> From<Option<T>> for Field {
    fn from(value: Option<T>) -> Self {
        match value {
            Some(inner) => inner.into(),
            None => Self::Null,
        }
    }
}

/// A dataset row: camelCase field name → typed value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    fields: BTreeMap<&'static str, Field>,
}

impl Row {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder-style setter (the generators read like their TypeScript source).
    #[must_use]
    pub fn set(mut self, key: &'static str, value: impl Into<Field>) -> Self {
        self.fields.insert(key, value.into());
        self
    }

    /// In-place setter.
    pub fn put(&mut self, key: &'static str, value: impl Into<Field>) {
        self.fields.insert(key, value.into());
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Field> {
        self.fields.get(key)
    }

    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.fields.contains_key(key)
    }

    /// Removes a field (used for optional columns before a write).
    pub fn remove(&mut self, key: &str) -> Option<Field> {
        self.fields.remove(key)
    }

    #[must_use]
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.fields.get(key) {
            Some(Field::Text(value)) => Some(value.as_str()),
            _ => None,
        }
    }

    #[must_use]
    pub fn text_owned(&self, key: &str) -> Option<String> {
        self.text(key).map(str::to_string)
    }

    #[must_use]
    pub fn text_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.text(key).unwrap_or(default)
    }

    /// The row id; every generated collection row carries one.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.text("id")
    }

    #[must_use]
    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.fields.get(key) {
            Some(Field::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn int(&self, key: &str) -> Option<i64> {
        match self.fields.get(key) {
            Some(Field::Int(value)) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn decimal(&self, key: &str) -> Option<Decimal> {
        match self.fields.get(key) {
            Some(Field::Decimal(value)) => Some(*value),
            _ => None,
        }
    }

    /// A money field as its four-decimal string (a decimal or a decimal string).
    #[must_use]
    pub fn money(&self, key: &str) -> Option<String> {
        match self.fields.get(key) {
            Some(Field::Decimal(value)) => Some(crate::synthetic_seed::money::money(*value)),
            Some(Field::Text(text)) => Some(text.clone()),
            _ => None,
        }
    }

    /// A money field parsed to an exact decimal.
    #[must_use]
    pub fn amount(&self, key: &str) -> Option<Decimal> {
        match self.fields.get(key) {
            Some(Field::Decimal(value)) => Some(*value),
            Some(Field::Text(text)) => Decimal::from_str_exact(text.trim()).ok(),
            _ => None,
        }
    }

    #[must_use]
    pub fn time(&self, key: &str) -> Option<NaiveDateTime> {
        match self.fields.get(key) {
            Some(Field::Time(value)) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn date(&self, key: &str) -> Option<NaiveDate> {
        match self.fields.get(key) {
            Some(Field::Date(value)) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn json(&self, key: &str) -> Option<&Value> {
        match self.fields.get(key) {
            Some(Field::Json(value)) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn text_array(&self, key: &str) -> Option<&[String]> {
        match self.fields.get(key) {
            Some(Field::TextArray(value)) => Some(value.as_slice()),
            _ => None,
        }
    }

    #[must_use]
    pub fn bytes(&self, key: &str) -> Option<&[u8]> {
        match self.fields.get(key) {
            Some(Field::Bytes(value)) => Some(value.as_slice()),
            _ => None,
        }
    }

    #[must_use]
    pub fn keys(&self) -> BTreeSet<&'static str> {
        self.fields.keys().copied().collect()
    }
}

/// The 56 in-memory collections (`SyntheticDataset`).
#[derive(Debug, Clone, Default)]
pub struct Dataset {
    pub users: Vec<Row>,
    pub user_identities: Vec<Row>,
    pub merchants: Vec<Row>,
    pub join_requests: Vec<Row>,
    pub kyb_documents: Vec<Row>,
    pub beneficial_owners: Vec<Row>,
    pub wallets: Vec<Row>,
    pub gl_accounts: Vec<Row>,
    pub gl_account_shards: Vec<Row>,
    pub applications: Vec<Row>,
    pub access_tokens: Vec<Row>,
    pub access_token_ips: Vec<Row>,
    pub pos_terminals: Vec<Row>,
    pub pos_screens: Vec<Row>,
    pub commission_profiles: Vec<Row>,
    pub credential_sets: Vec<Row>,
    pub gateway_versions: Vec<Row>,
    pub gateway_version_evidence: Vec<Row>,
    pub gateway_environments: Vec<Row>,
    pub gateway_auths: Vec<Row>,
    pub gateway_settings: Vec<Row>,
    pub confirmation_channels: Vec<Row>,
    pub rails: Vec<Row>,
    pub rail_fields: Vec<Row>,
    pub rail_routes: Vec<Row>,
    pub widgets: Vec<Row>,
    pub redirects: Vec<Row>,
    pub poll_policies: Vec<Row>,
    pub statement_sources: Vec<Row>,
    pub payment_links: Vec<Row>,
    pub attempt_groups: Vec<Row>,
    pub payment_attempts: Vec<Row>,
    pub attempt_step_logs: Vec<Row>,
    pub inbound_events: Vec<Row>,
    pub journal_entries: Vec<Row>,
    pub journal_lines: Vec<Row>,
    pub gateway_health_samples: Vec<Row>,
    pub reconciliation_runs: Vec<Row>,
    pub reconciliation_items: Vec<Row>,
    pub disputes: Vec<Row>,
    pub adjustments: Vec<Row>,
    pub cashout_requests: Vec<Row>,
    pub aml_screenings: Vec<Row>,
    pub aml_screening_matches: Vec<Row>,
    pub aml_cases: Vec<Row>,
    pub regulatory_reports: Vec<Row>,
    pub operator_cases: Vec<Row>,
    pub approval_requests: Vec<Row>,
    pub notifications: Vec<Row>,
    pub notification_templates: Vec<Row>,
    pub audit_logs: Vec<Row>,
    pub detail_change_logs: Vec<Row>,
    pub velocity_rules: Vec<Row>,
    pub aml_rules: Vec<Row>,
    pub reporting_rules: Vec<Row>,
    pub platform_settings: Vec<Row>,
}

macro_rules! collections {
    ($self:ident) => {
        [
            ("users", &$self.users),
            ("userIdentities", &$self.user_identities),
            ("merchants", &$self.merchants),
            ("joinRequests", &$self.join_requests),
            ("kybDocuments", &$self.kyb_documents),
            ("beneficialOwners", &$self.beneficial_owners),
            ("wallets", &$self.wallets),
            ("glAccounts", &$self.gl_accounts),
            ("glAccountShards", &$self.gl_account_shards),
            ("applications", &$self.applications),
            ("accessTokens", &$self.access_tokens),
            ("accessTokenIps", &$self.access_token_ips),
            ("posTerminals", &$self.pos_terminals),
            ("posScreens", &$self.pos_screens),
            ("commissionProfiles", &$self.commission_profiles),
            ("credentialSets", &$self.credential_sets),
            ("gatewayVersions", &$self.gateway_versions),
            ("gatewayVersionEvidence", &$self.gateway_version_evidence),
            ("gatewayEnvironments", &$self.gateway_environments),
            ("gatewayAuths", &$self.gateway_auths),
            ("gatewaySettings", &$self.gateway_settings),
            ("confirmationChannels", &$self.confirmation_channels),
            ("rails", &$self.rails),
            ("railFields", &$self.rail_fields),
            ("railRoutes", &$self.rail_routes),
            ("widgets", &$self.widgets),
            ("redirects", &$self.redirects),
            ("pollPolicies", &$self.poll_policies),
            ("statementSources", &$self.statement_sources),
            ("paymentLinks", &$self.payment_links),
            ("attemptGroups", &$self.attempt_groups),
            ("paymentAttempts", &$self.payment_attempts),
            ("attemptStepLogs", &$self.attempt_step_logs),
            ("inboundEvents", &$self.inbound_events),
            ("journalEntries", &$self.journal_entries),
            ("journalLines", &$self.journal_lines),
            ("gatewayHealthSamples", &$self.gateway_health_samples),
            ("reconciliationRuns", &$self.reconciliation_runs),
            ("reconciliationItems", &$self.reconciliation_items),
            ("disputes", &$self.disputes),
            ("adjustments", &$self.adjustments),
            ("cashoutRequests", &$self.cashout_requests),
            ("amlScreenings", &$self.aml_screenings),
            ("amlScreeningMatches", &$self.aml_screening_matches),
            ("amlCases", &$self.aml_cases),
            ("regulatoryReports", &$self.regulatory_reports),
            ("operatorCases", &$self.operator_cases),
            ("approvalRequests", &$self.approval_requests),
            ("notifications", &$self.notifications),
            ("notificationTemplates", &$self.notification_templates),
            ("auditLogs", &$self.audit_logs),
            ("detailChangeLogs", &$self.detail_change_logs),
            ("velocityRules", &$self.velocity_rules),
            ("amlRules", &$self.aml_rules),
            ("reportingRules", &$self.reporting_rules),
            ("platformSettings", &$self.platform_settings),
        ]
    };
}

impl Dataset {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The named collections in the TypeScript dataset order (56 entries).
    #[must_use]
    pub fn collections(&self) -> Vec<(&'static str, &Vec<Row>)> {
        collections!(self).into_iter().collect()
    }

    /// A named collection.
    #[must_use]
    pub fn collection(&self, name: &str) -> Option<&Vec<Row>> {
        collections!(self)
            .into_iter()
            .find(|(candidate, _)| *candidate == name)
            .map(|(_, rows)| rows)
    }

    /// A mutable named collection (the pending-secret pass needs it).
    pub fn collection_mut(&mut self, name: &str) -> Option<&mut Vec<Row>> {
        match name {
            "users" => Some(&mut self.users),
            "userIdentities" => Some(&mut self.user_identities),
            "merchants" => Some(&mut self.merchants),
            "joinRequests" => Some(&mut self.join_requests),
            "kybDocuments" => Some(&mut self.kyb_documents),
            "beneficialOwners" => Some(&mut self.beneficial_owners),
            "wallets" => Some(&mut self.wallets),
            "glAccounts" => Some(&mut self.gl_accounts),
            "glAccountShards" => Some(&mut self.gl_account_shards),
            "applications" => Some(&mut self.applications),
            "accessTokens" => Some(&mut self.access_tokens),
            "accessTokenIps" => Some(&mut self.access_token_ips),
            "posTerminals" => Some(&mut self.pos_terminals),
            "posScreens" => Some(&mut self.pos_screens),
            "commissionProfiles" => Some(&mut self.commission_profiles),
            "credentialSets" => Some(&mut self.credential_sets),
            "gatewayVersions" => Some(&mut self.gateway_versions),
            "gatewayVersionEvidence" => Some(&mut self.gateway_version_evidence),
            "gatewayEnvironments" => Some(&mut self.gateway_environments),
            "gatewayAuths" => Some(&mut self.gateway_auths),
            "gatewaySettings" => Some(&mut self.gateway_settings),
            "confirmationChannels" => Some(&mut self.confirmation_channels),
            "rails" => Some(&mut self.rails),
            "railFields" => Some(&mut self.rail_fields),
            "railRoutes" => Some(&mut self.rail_routes),
            "widgets" => Some(&mut self.widgets),
            "redirects" => Some(&mut self.redirects),
            "pollPolicies" => Some(&mut self.poll_policies),
            "statementSources" => Some(&mut self.statement_sources),
            "paymentLinks" => Some(&mut self.payment_links),
            "attemptGroups" => Some(&mut self.attempt_groups),
            "paymentAttempts" => Some(&mut self.payment_attempts),
            "attemptStepLogs" => Some(&mut self.attempt_step_logs),
            "inboundEvents" => Some(&mut self.inbound_events),
            "journalEntries" => Some(&mut self.journal_entries),
            "journalLines" => Some(&mut self.journal_lines),
            "gatewayHealthSamples" => Some(&mut self.gateway_health_samples),
            "reconciliationRuns" => Some(&mut self.reconciliation_runs),
            "reconciliationItems" => Some(&mut self.reconciliation_items),
            "disputes" => Some(&mut self.disputes),
            "adjustments" => Some(&mut self.adjustments),
            "cashoutRequests" => Some(&mut self.cashout_requests),
            "amlScreenings" => Some(&mut self.aml_screenings),
            "amlScreeningMatches" => Some(&mut self.aml_screening_matches),
            "amlCases" => Some(&mut self.aml_cases),
            "regulatoryReports" => Some(&mut self.regulatory_reports),
            "operatorCases" => Some(&mut self.operator_cases),
            "approvalRequests" => Some(&mut self.approval_requests),
            "notifications" => Some(&mut self.notifications),
            "notificationTemplates" => Some(&mut self.notification_templates),
            "auditLogs" => Some(&mut self.audit_logs),
            "detailChangeLogs" => Some(&mut self.detail_change_logs),
            "velocityRules" => Some(&mut self.velocity_rules),
            "amlRules" => Some(&mut self.aml_rules),
            "reportingRules" => Some(&mut self.reporting_rules),
            "platformSettings" => Some(&mut self.platform_settings),
            _ => None,
        }
    }

    /// Every row id of a collection.
    #[must_use]
    pub fn ids(&self, name: &str) -> BTreeSet<String> {
        self.collection(name)
            .map(|rows| {
                rows.iter()
                    .filter_map(Row::id)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Row counts per collection name (the audit and the summary use this).
    #[must_use]
    pub fn counts(&self) -> BTreeMap<String, u64> {
        self.collections()
            .into_iter()
            .map(|(name, rows)| (name.to_string(), rows.len() as u64))
            .collect()
    }

    /// Total number of rows in the graph.
    #[must_use]
    pub fn total_rows(&self) -> u64 {
        self.collections()
            .into_iter()
            .map(|(_, rows)| rows.len() as u64)
            .sum()
    }

    /// Finds a row by id in a collection.
    #[must_use]
    pub fn find(&self, name: &str, id: &str) -> Option<&Row> {
        self.collection(name)?
            .iter()
            .find(|row| row.id() == Some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataset_has_the_56_typescript_collections() {
        let dataset = Dataset::new();
        assert_eq!(dataset.collections().len(), 56);
        assert_eq!(dataset.total_rows(), 0);
    }

    #[test]
    fn typed_fields_round_trip() {
        let row = Row::new()
            .set("id", "abc")
            .set("amount", Decimal::new(123_456, 4))
            .set("count", 3_i64)
            .set("flag", true)
            .set("optional", Field::Null);
        assert_eq!(row.id(), Some("abc"));
        assert_eq!(row.money("amount").as_deref(), Some("12.3456"));
        assert_eq!(row.int("count"), Some(3));
        assert_eq!(row.bool("flag"), Some(true));
        assert!(matches!(row.get("optional"), Some(Field::Null)));
    }

    #[test]
    fn collection_mut_finds_the_named_field() {
        let mut dataset = Dataset::new();
        dataset
            .collection_mut("users")
            .expect("users")
            .push(Row::new().set("id", "u1"));
        assert!(dataset.find("users", "u1").is_some());
        assert_eq!(dataset.counts().get("users"), Some(&1));
        assert!(dataset.collection_mut("nope").is_none());
    }
}
