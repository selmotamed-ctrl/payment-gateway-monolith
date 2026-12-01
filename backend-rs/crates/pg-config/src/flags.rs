//! Feature flags evaluator with plane allow-lists, merchant overrides, and deterministic
//! percentage rollouts (`E-F03`).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagRules {
    #[serde(default)]
    pub planes: BTreeSet<String>,
    #[serde(default)]
    pub allow_merchants: BTreeSet<String>,
    #[serde(default)]
    pub deny_merchants: BTreeSet<String>,
    #[serde(default)]
    pub rollout_percent: Option<u8>,
    #[serde(default)]
    pub starts_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub ends_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureFlag {
    pub key: String,
    pub description: String,
    pub enabled: bool,
    pub rules: FlagRules,
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagEvaluation {
    pub key: String,
    pub enabled: bool,
    pub reason: &'static str,
    pub version: i32,
}

/// FNV-1a 32 over UTF-16 code units for deterministic merchant rollouts (`E-F03`).
#[must_use]
pub fn fnv1a32_utf16(value: &str) -> u32 {
    const OFFSET_BASIS: u32 = 0x811c_9dc5;
    const PRIME: u32 = 0x0100_0193;
    let mut hash = OFFSET_BASIS;
    for unit in value.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

#[must_use]
pub fn evaluate_flag(
    flag: &FeatureFlag,
    plane: &str,
    merchant_id: Option<&str>,
    now: DateTime<Utc>,
) -> FlagEvaluation {
    if !flag.enabled {
        return FlagEvaluation {
            key: flag.key.clone(),
            enabled: false,
            reason: "disabled",
            version: flag.version,
        };
    }
    if flag.rules.starts_at.is_some_and(|s| now < s) || flag.rules.ends_at.is_some_and(|e| now >= e)
    {
        return FlagEvaluation {
            key: flag.key.clone(),
            enabled: false,
            reason: "outside_window",
            version: flag.version,
        };
    }
    if !flag.rules.planes.is_empty() && !flag.rules.planes.contains(plane) {
        return FlagEvaluation {
            key: flag.key.clone(),
            enabled: false,
            reason: "plane_excluded",
            version: flag.version,
        };
    }
    if let Some(mid) = merchant_id {
        if flag.rules.deny_merchants.contains(mid) {
            return FlagEvaluation {
                key: flag.key.clone(),
                enabled: false,
                reason: "merchant_denied",
                version: flag.version,
            };
        }
        if flag.rules.allow_merchants.contains(mid) {
            return FlagEvaluation {
                key: flag.key.clone(),
                enabled: true,
                reason: "merchant_allowlisted",
                version: flag.version,
            };
        }
        if let Some(pct) = flag.rules.rollout_percent {
            let bucket = (fnv1a32_utf16(mid) % 100) as u8;
            let on = bucket < pct.min(100);
            return FlagEvaluation {
                key: flag.key.clone(),
                enabled: on,
                reason: if on {
                    "percentage_in"
                } else {
                    "percentage_out"
                },
                version: flag.version,
            };
        }
    } else if flag.rules.rollout_percent.is_some() {
        return FlagEvaluation {
            key: flag.key.clone(),
            enabled: false,
            reason: "percentage_missing_merchant",
            version: flag.version,
        };
    }
    FlagEvaluation {
        key: flag.key.clone(),
        enabled: true,
        reason: "default_on",
        version: flag.version,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_deny_allow_and_percentage_deterministically() {
        let now = Utc::now();
        let mut flag = FeatureFlag {
            key: "async_inbound_v2".to_owned(),
            description: "Async inbound webhook ingestion".to_owned(),
            enabled: true,
            rules: FlagRules {
                planes: ["LIVE".to_owned()].into_iter().collect(),
                allow_merchants: ["m-vip".to_owned()].into_iter().collect(),
                deny_merchants: ["m-blocked".to_owned()].into_iter().collect(),
                rollout_percent: Some(50),
                starts_at: None,
                ends_at: None,
            },
            version: 3,
        };

        assert!(!evaluate_flag(&flag, "LIVE", Some("m-blocked"), now).enabled);
        assert!(evaluate_flag(&flag, "LIVE", Some("m-vip"), now).enabled);
        assert!(!evaluate_flag(&flag, "SANDBOX", Some("m-vip"), now).enabled);

        flag.rules.rollout_percent = Some(100);
        assert!(evaluate_flag(&flag, "LIVE", Some("m-any"), now).enabled);
    }
}
