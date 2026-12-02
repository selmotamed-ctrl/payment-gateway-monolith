//! Code-owned configuration definitions, JSON Schema generation (`schemars`), and scoped
//! resolution (`E-F01` + Chapter 6 §13 OD-1..OD-11 decision table).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Allowed configuration scopes ordered from most specific to broadest (`E-F01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConfigScope {
    Application,
    Merchant,
    Rail,
    Gateway,
    Jurisdiction,
    Platform,
}

impl ConfigScope {
    pub const PRECEDENCE: [Self; 6] = [
        Self::Application,
        Self::Merchant,
        Self::Rail,
        Self::Gateway,
        Self::Jurisdiction,
        Self::Platform,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Application => "APPLICATION",
            Self::Merchant => "MERCHANT",
            Self::Rail => "RAIL",
            Self::Gateway => "GATEWAY",
            Self::Jurisdiction => "JURISDICTION",
            Self::Platform => "PLATFORM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigSensitivity {
    Public,
    Internal,
    Secret,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigReloadMode {
    Live,
    Restart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigDefinition {
    pub key: String,
    pub definition_version: i32,
    pub schema_json: Value,
    pub scopes: Vec<ConfigScope>,
    pub default_json: Value,
    pub sensitivity: ConfigSensitivity,
    pub requires_approval: Option<String>,
    pub reload_mode: ConfigReloadMode,
    pub owner_team: String,
    pub label_en: String,
    pub label_ar: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopedSettingValue {
    pub key: String,
    pub scope_type: ConfigScope,
    pub scope_id: String,
    pub version: i32,
    pub value_json: Value,
    pub effective_from: Option<DateTime<Utc>>,
    pub effective_to: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedSetting {
    pub key: String,
    pub value: Value,
    pub source_scope: Option<ConfigScope>,
    pub source_scope_id: Option<String>,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ScreeningProviderConfig {
    pub provider: String,
    pub strict_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FourEyesPolicyConfig {
    pub required_approvals: u32,
    pub allow_self_approval: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CashoutApprovalConfig {
    pub requires_approval: bool,
    /// Decimal string compared against the requested amount; absent means "always require".
    pub approval_threshold: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CollectionTtlCeilings {
    pub default_hours: u32,
    pub max_hours: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CheckoutSupportConfig {
    pub support_email: String,
    pub support_phone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CommunicationChannelConfig {
    pub enabled: bool,
    pub max_retries: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GoogleAuthConfig {
    pub enabled: bool,
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GoAmlConfig {
    pub reporting_entity_id: String,
    pub schema_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StringValueConfig {
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PositiveIntConfig {
    pub value: u32,
}

/// Code-owned configuration registry (`E-F01`, §13 decision table).
#[derive(Debug, Clone, Default)]
pub struct ConfigRegistry {
    defs: BTreeMap<String, ConfigDefinition>,
}

impl ConfigRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, def: ConfigDefinition) {
        self.defs.insert(def.key.clone(), def);
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ConfigDefinition> {
        self.defs.get(key)
    }

    #[must_use]
    pub fn definitions(&self) -> Vec<&ConfigDefinition> {
        self.defs.values().collect()
    }

    /// Bus invalidation topic for key updates (`configuration:<key>`).
    #[must_use]
    pub fn invalidation_topic(key: &str) -> String {
        format!("configuration:{key}")
    }

    /// Build the canonical platform configuration registry including §13 OD decisions.
    #[must_use]
    pub fn builtin() -> Self {
        let mut reg = Self::new();
        reg.register(ConfigDefinition {
            key: "platform.jurisdiction".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(StringValueConfig))
                .unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform],
            default_json: serde_json::json!({ "value": "LY" }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "platform".to_owned(),
            label_en: "Default Jurisdiction".to_owned(),
            label_ar: "الولاية القضائية الافتراضية".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "screening.provider".to_owned(), // OD-3
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(ScreeningProviderConfig)).unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform, ConfigScope::Jurisdiction],
            default_json: serde_json::json!({ "provider": "INTERNAL_SANCTIONS", "strict_mode": true }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "compliance".to_owned(),
            label_en: "AML Screening Provider".to_owned(),
            label_ar: "مزود فحص مكافحة غسل الأموال".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "retention.kyb_years".to_owned(), // OD-4
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(PositiveIntConfig))
                .unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform, ConfigScope::Jurisdiction],
            default_json: serde_json::json!({ "value": 7 }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "compliance".to_owned(),
            label_en: "KYB Document Retention (Years)".to_owned(),
            label_ar: "مدة حفظ مستندات اعرف عميلك (سنوات)".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "join_request.four_eyes_policy".to_owned(), // OD-2 + OD-6 single source
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(FourEyesPolicyConfig)).unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform, ConfigScope::Jurisdiction],
            default_json: serde_json::json!({ "required_approvals": 1, "allow_self_approval": false }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "governance".to_owned(),
            label_en: "Join Request Four-Eyes Policy".to_owned(),
            label_ar: "سياسة المراجعة الثنائية لطلبات الانضمام".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "payouts.cashout_approval".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(CashoutApprovalConfig))
                .unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform],
            default_json: serde_json::json!({ "requiresApproval": false, "approvalThreshold": "0" }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "finance".to_owned(),
            label_en: "Cash-out Maker-Checker Policy".to_owned(),
            label_ar: "سياسة الاعتماد المزدوج للسحب النقدي".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "collection.ttl_ceilings".to_owned(), // OD-7
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(CollectionTtlCeilings))
                .unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform, ConfigScope::Merchant],
            default_json: serde_json::json!({ "default_hours": 24, "max_hours": 720 }),
            sensitivity: ConfigSensitivity::Public,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "core".to_owned(),
            label_en: "Collection Link TTL Ceilings".to_owned(),
            label_ar: "الحد الأقصى لصلاحية روابط الدفع".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "checkout.support_config".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(CheckoutSupportConfig)).unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform, ConfigScope::Merchant],
            default_json: serde_json::json!({ "support_email": "support@payment-gateway.local", "support_phone": "+218210000000" }),
            sensitivity: ConfigSensitivity::Public,
            requires_approval: None,
            reload_mode: ConfigReloadMode::Live,
            owner_team: "checkout".to_owned(),
            label_en: "Checkout Support Contact".to_owned(),
            label_ar: "بيانات دعم صفحة الدفع".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "communication.smtp".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(CommunicationChannelConfig))
                .unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform],
            default_json: serde_json::json!({ "enabled": true, "max_retries": 5 }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "platform".to_owned(),
            label_en: "SMTP Delivery Policy".to_owned(),
            label_ar: "سياسة البريد الإلكتروني".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "communication.sms".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(CommunicationChannelConfig))
                .unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform],
            default_json: serde_json::json!({ "enabled": true, "max_retries": 3 }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "platform".to_owned(),
            label_en: "SMS Delivery Policy".to_owned(),
            label_ar: "سياسة الرسائل القصيرة".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "auth.google".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(GoogleAuthConfig)).unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform],
            default_json: serde_json::json!({ "enabled": false, "client_id": "" }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "security".to_owned(),
            label_en: "Google SSO Configuration".to_owned(),
            label_ar: "إعدادات تسجيل الدخول عبر قوقل".to_owned(),
        });
        reg.register(ConfigDefinition {
            key: "goaml.filing".to_owned(),
            definition_version: 1,
            schema_json: serde_json::to_value(schema_for!(GoAmlConfig)).unwrap_or(Value::Null),
            scopes: vec![ConfigScope::Platform, ConfigScope::Jurisdiction],
            default_json: serde_json::json!({ "reporting_entity_id": "PG-LY-001", "schema_version": "5.0.2" }),
            sensitivity: ConfigSensitivity::Internal,
            requires_approval: Some("PLATFORM_SETTING".to_owned()),
            reload_mode: ConfigReloadMode::Live,
            owner_team: "compliance".to_owned(),
            label_en: "goAML Filing Settings".to_owned(),
            label_ar: "إعدادات تقارير الامتثال المالي".to_owned(),
        });
        reg
    }

    /// Resolve a setting following strict precedence (`APPLICATION -> MERCHANT -> RAIL -> GATEWAY
    /// -> JURISDICTION -> PLATFORM -> definition default`) constrained by `[effective_from,
    /// effective_to)` (`E-F01`).
    #[must_use]
    pub fn resolve(
        &self,
        key: &str,
        scope_chain: &[(ConfigScope, &str)],
        candidates: &[ScopedSettingValue],
        now: DateTime<Utc>,
    ) -> Option<ResolvedSetting> {
        let def = self.defs.get(key)?;
        for scope in ConfigScope::PRECEDENCE {
            if let Some((_, target_id)) = scope_chain.iter().find(|(s, _)| *s == scope) {
                if let Some(best) = candidates
                    .iter()
                    .filter(|c| {
                        c.key == key
                            && c.scope_type == scope
                            && c.scope_id == *target_id
                            && c.effective_from.is_none_or(|f| now >= f)
                            && c.effective_to.is_none_or(|t| now < t)
                    })
                    .max_by_key(|c| c.version)
                {
                    return Some(ResolvedSetting {
                        key: key.to_owned(),
                        value: best.value_json.clone(),
                        source_scope: Some(scope),
                        source_scope_id: Some((*target_id).to_owned()),
                        version: best.version,
                    });
                }
            }
        }
        Some(ResolvedSetting {
            key: key.to_owned(),
            value: def.default_json.clone(),
            source_scope: None,
            source_scope_id: None,
            version: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn resolves_scope_precedence_and_effective_windows() {
        let reg = ConfigRegistry::builtin();
        let now = Utc::now();
        let candidates = vec![
            ScopedSettingValue {
                key: "collection.ttl_ceilings".to_owned(),
                scope_type: ConfigScope::Platform,
                scope_id: "".to_owned(),
                version: 1,
                value_json: serde_json::json!({ "default_hours": 48, "max_hours": 500 }),
                effective_from: Some(now - Duration::hours(2)),
                effective_to: None,
            },
            ScopedSettingValue {
                key: "collection.ttl_ceilings".to_owned(),
                scope_type: ConfigScope::Merchant,
                scope_id: "m-1".to_owned(),
                version: 2,
                value_json: serde_json::json!({ "default_hours": 12, "max_hours": 72 }),
                effective_from: Some(now - Duration::hours(1)),
                effective_to: Some(now + Duration::hours(2)),
            },
        ];

        let chain = [(ConfigScope::Merchant, "m-1"), (ConfigScope::Platform, "")];
        let resolved = reg
            .resolve("collection.ttl_ceilings", &chain, &candidates, now)
            .expect("setting exists");
        assert_eq!(resolved.source_scope, Some(ConfigScope::Merchant));
        assert_eq!(resolved.version, 2);
        assert_eq!(resolved.value["default_hours"], 12);
    }
}
