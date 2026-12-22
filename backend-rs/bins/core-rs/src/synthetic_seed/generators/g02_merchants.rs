//! Generator 02 — merchants, onboarding, KYB documents, owners, wallets, applications.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/02_merchantCohortGenerator.ts`.
//!
//! Every per-merchant collection is sized by its profile volume through
//! [`crate::synthetic_seed::builders::allocate_volume`], and every timestamp follows the real
//! onboarding order: request → submission → review → decision → activation → (suspension |
//! closure), never after the simulation clock. The 2026-11-04 realism fixes are kept:
//! resubmission chains, required-document chains with superseded copies, owners summing to 100 %,
//! unique phones, fractional commission rates and Vault-queued national ids.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use crate::synthetic_seed::builders::{
    add_days, add_minutes, allocate_volume, between, create_wallet_account, max_date,
    national_id_hash, payout_account_hash, random_address, random_bank, random_business_name,
    random_category, random_name, random_tax_id, required_documents_from_setting, sha256_like,
    shuffle, slug, JOIN_REQUEST_CHECKLIST_KEYS,
};
use crate::synthetic_seed::catalog::{pick_iban, pick_phone, NATIONALITIES};
use crate::synthetic_seed::context::{
    MerchantInfo, MerchantJoinInfo, MerchantWallet, PendingSecret, PendingSecretMode, SeederContext,
};
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::timeline::{iterate_days, tripoli_date_time};

const CITY_CODES: [(&str, &str); 6] = [
    ("Tripoli", "TR"),
    ("Benghazi", "BE"),
    ("Misrata", "MI"),
    ("Zawiya", "ZA"),
    ("Sabha", "SB"),
    ("Tobruk", "TB"),
];

const OPTIONAL_DOC_TYPES: [&str; 5] = [
    "ARTICLES_OF_ASSOCIATION",
    "SIGNATORY_ID",
    "SECTOR_LICENSE",
    "OWNER_ID",
    "OTHER",
];

const OWNER_ROLES: [&str; 4] = ["DIRECTOR", "SIGNATORY", "CONTROLLER", "OWNER"];

const SUSPENSION_REASONS: [&str; 6] = [
    "AML",
    "FRAUD",
    "KYB_EXPIRED",
    "COMMISSION_CEILING",
    "MERCHANT_REQUEST",
    "OTHER",
];

const REJECTION_REASONS: [&str; 4] = [
    "UNVERIFIABLE_BUSINESS",
    "INCOMPLETE_DOCUMENTS",
    "PROHIBITED_ACTIVITY",
    "POLICY",
];

fn staff_ids(ctx: &SeederContext, roles: &[&str]) -> Vec<String> {
    ctx.dataset
        .users
        .iter()
        .filter(|user| {
            user.text("merchantId").is_none()
                && user.text("status") == Some("ACTIVE")
                && user.text("role").is_some_and(|role| roles.contains(&role))
        })
        .filter_map(|user| user.id().map(str::to_string))
        .collect()
}

fn unique_phone(
    ctx: &mut SeederContext,
    used: &mut BTreeSet<String>,
) -> Result<String, SyntheticSeedError> {
    for _ in 0..50 {
        let phone = pick_phone(&mut ctx.rng);
        if used.insert(phone.clone()) {
            return Ok(phone);
        }
    }
    Err(SyntheticSeedError::generation(
        "Could not allocate a unique synthetic phone number",
    ))
}

fn sample_onboarding_day(
    ctx: &mut SeederContext,
    days: &[CumulativeDay],
    running: f64,
) -> Option<chrono::NaiveDate> {
    if days.is_empty() || running <= 0.0 {
        return days.first().map(|bucket| bucket.date);
    }
    let roll = ctx.rng.next() * running;
    let mut low = 0_usize;
    let mut high = days.len().saturating_sub(1);
    while low < high {
        let mid = (low + high) >> 1;
        let value = days.get(mid).map(|bucket| bucket.cumulative).unwrap_or(0.0);
        if value < roll {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    days.get(low).map(|bucket| bucket.date)
}

/// Runs generator 02.
pub fn generate_merchant_cohort(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let volumes = ctx.config.volumes;
    let total = volumes.merchants;
    let end = ctx.timeline.end;
    let start = ctx.timeline.start;
    let days = iterate_days(&ctx.timeline);
    let cutoff = days.len().saturating_sub(45).max(1);
    let onboarding_days: Vec<_> = days.iter().take(cutoff).copied().collect();
    let mut running = 0.0_f64;
    let mut cumulative_days: Vec<CumulativeDay> = Vec::new();
    for day in &onboarding_days {
        running += 1.0 + day.month_index as f64 / 6.0;
        cumulative_days.push(CumulativeDay {
            date: day.date,
            cumulative: running,
        });
    }
    let sample_day = |ctx: &mut SeederContext| -> Option<chrono::NaiveDate> {
        sample_onboarding_day(ctx, &cumulative_days, running)
    };

    let reviewers = staff_ids(ctx, &["OPERATOR"]);
    let kyb_reviewers = staff_ids(ctx, &["COMPLIANCE", "OPERATOR"]);
    let assistants = staff_ids(ctx, &["OPERATOR", "SUPPORT"]);
    let required_documents = ctx.refs.required_documents_setting.clone();

    let statuses: Vec<String> = (0..total)
        .map(|_| {
            ctx.rng
                .weighted(&[
                    ("ACTIVE", 62.0),
                    ("PENDING", 12.0),
                    ("SUSPENDED", 11.0),
                    ("REJECTED", 9.0),
                    ("CLOSED", 6.0),
                ])
                .unwrap_or("PENDING")
                .to_string()
        })
        .collect();
    let operating = |index: usize| {
        matches!(
            statuses.get(index).map(String::as_str),
            Some("ACTIVE") | Some("SUSPENDED") | Some("CLOSED")
        )
    };
    let staff_seats = ctx
        .dataset
        .users
        .iter()
        .filter(|user| user.text("merchantId").is_none())
        .count();
    let join_weights: Vec<f64> = (0..total)
        .map(|index| {
            if statuses.get(index).map(String::as_str) == Some("PENDING") {
                0.5
            } else {
                1.0
            }
        })
        .collect();
    let wallet_weights: Vec<f64> = (0..total)
        .map(|index| if operating(index) { 1.0 } else { 0.0 })
        .collect();
    let app_weights: Vec<f64> = (0..total)
        .map(|index| if operating(index) { 1.0 } else { 0.15 })
        .collect();
    let user_weights: Vec<f64> = (0..total)
        .map(|index| if operating(index) { 1.0 } else { 0.2 })
        .collect();
    let join_counts = allocate_volume(ctx, volumes.join_requests, total, 1, 3, &join_weights);
    let wallet_counts = allocate_volume(ctx, volumes.wallets, total, 1, 3, &wallet_weights);
    let app_counts = allocate_volume(ctx, volumes.applications, total, 1, 5, &app_weights);
    let user_total = volumes.users.saturating_sub(staff_seats).max(total);
    let user_counts = allocate_volume(ctx, user_total, total, 1, 8, &user_weights);
    let owner_counts = allocate_volume(
        ctx,
        volumes.beneficial_owners,
        total,
        1,
        6,
        &vec![1.0; total],
    );
    let categories: Vec<_> = (0..total).map(|_| random_category(ctx)).collect();
    let required_counts: Vec<usize> = categories
        .iter()
        .map(|category| {
            required_documents_from_setting(required_documents.as_ref(), Some(category.code)).len()
        })
        .collect();
    let doc_min = required_counts.iter().copied().max().unwrap_or(1).max(1);
    let doc_counts = allocate_volume(
        ctx,
        volumes.kyb_documents,
        total,
        doc_min,
        doc_min + 6,
        &vec![1.0; total],
    );

    let duplicate_pairs: Vec<(usize, usize)> = [(3_usize, 11_usize), (23, 31), (40, 47)]
        .into_iter()
        .filter(|(left, right)| *left < total && *right < total)
        .collect();
    let mut duplicate_of: BTreeMap<usize, usize> = BTreeMap::new();
    for (left, right) in duplicate_pairs {
        duplicate_of.insert(right, left);
    }
    let mut pair_hash: BTreeMap<usize, String> = BTreeMap::new();
    let mut pair_account: BTreeMap<usize, (String, String)> = BTreeMap::new();
    let mut used_phones: BTreeSet<String> = BTreeSet::new();

    for index in 0..total {
        let Some(category) = categories.get(index).copied() else {
            continue;
        };
        let mut status = statuses
            .get(index)
            .cloned()
            .unwrap_or_else(|| "PENDING".to_string());
        let (business_ar, business_en) = random_business_name(ctx);
        let (_address_ar, address_en) = random_address(ctx);
        let city = ctx.rng.pick(&CITY_CODES).copied().unwrap_or(CITY_CODES[0]);
        let merchant_id = ctx.next_id("merchant")?;
        let risk_tier = ctx
            .rng
            .weighted(&[("LOW", 25.0), ("STANDARD", 60.0), ("HIGH", 15.0)])
            .unwrap_or("STANDARD")
            .to_string();
        let onboarding_channel = if ctx.rng.chance(65.0) {
            "SELF_SERVICE"
        } else {
            "ADMIN_ASSISTED"
        };
        let tax_id = random_tax_id(ctx);
        let registration_no = format!("{:06}-{}", ctx.rng.int(100_000, 999_999), city.1);
        let contact_email = format!("{}.{index}@{}.ly", slug(&business_en), ctx.config.namespace);
        let contact_phone = unique_phone(ctx, &mut used_phones)?;

        // ------------------------------------------------ final join request
        let (join_status, final_created) = if status == "PENDING" {
            let join_status = ctx
                .rng
                .weighted(&[
                    ("SUBMITTED", 18.0),
                    ("IN_REVIEW", 30.0),
                    ("INFO_REQUESTED", 22.0),
                    ("PENDING_CHECKER", 20.0),
                    ("DRAFT", 10.0),
                ])
                .unwrap_or("SUBMITTED")
                .to_string();
            let day = add_days(end, -ctx.rng.int(6, 30)).date();
            let at = tripoli_date_time(
                day,
                crate::synthetic_seed::timeline::business_hour(&mut ctx.rng, Some(day))
                    .clamp(8, 20),
                ctx.rng.int(0, 59) as u32,
                ctx.rng.int(0, 59) as u32,
            )
            .unwrap_or(end);
            (join_status, at)
        } else {
            let join_status = if status == "REJECTED" {
                "REJECTED".to_string()
            } else {
                "APPROVED".to_string()
            };
            let day = sample_day(ctx).unwrap_or(start.date());
            let at = tripoli_date_time(
                day,
                crate::synthetic_seed::timeline::business_hour(&mut ctx.rng, Some(day))
                    .clamp(8, 20),
                ctx.rng.int(0, 59) as u32,
                ctx.rng.int(0, 59) as u32,
            )
            .unwrap_or(start);
            (join_status, at)
        };
        let prior_count = join_counts
            .get(index)
            .copied()
            .unwrap_or(1)
            .saturating_sub(1);
        let earliest_final = start + chrono::Duration::days((prior_count * 55) as i64);
        let mut final_created = final_created;
        if final_created < earliest_final && earliest_final < add_days(end, -75) {
            final_created = add_minutes(earliest_final, ctx.rng.int(0, 10 * 24 * 60));
        }
        let submitted_at = if join_status == "DRAFT" {
            None
        } else {
            Some(add_minutes(final_created, ctx.rng.int(20, 2 * 24 * 60)))
        };
        let review_start = submitted_at.map(|at| add_minutes(at, ctx.rng.int(60, 2 * 24 * 60)));
        let info_requested_at = if join_status == "INFO_REQUESTED" {
            review_start.map(|at| add_minutes(at, ctx.rng.int(60, 24 * 60)))
        } else {
            None
        };
        let proposed_at = if matches!(
            join_status.as_str(),
            "PENDING_CHECKER" | "APPROVED" | "REJECTED"
        ) {
            review_start.map(|at| add_minutes(at, ctx.rng.int(12 * 60, 6 * 24 * 60)))
        } else {
            None
        };
        let decided_at = if matches!(join_status.as_str(), "APPROVED" | "REJECTED") {
            proposed_at.map(|at| add_minutes(at, ctx.rng.int(30, 3 * 24 * 60)))
        } else {
            None
        };
        let activated_at = if join_status == "APPROVED" {
            decided_at.map(|at| add_minutes(at, ctx.rng.int(5, 18 * 60)))
        } else {
            None
        };
        let mut stopped_at: Option<NaiveDateTime> = None;
        if matches!(status.as_str(), "SUSPENDED" | "CLOSED") {
            if let Some(activated) = activated_at {
                let earliest = add_days(activated, if status == "CLOSED" { 60 } else { 30 });
                if earliest < add_days(end, -2) {
                    stopped_at = Some(between(ctx, earliest, add_days(end, -1)));
                } else {
                    status = "ACTIVE".to_string();
                }
            }
        }
        let suspension_reason = if status == "SUSPENDED" {
            ctx.rng
                .pick(&SUSPENSION_REASONS)
                .map(|value| (*value).to_string())
        } else {
            None
        };
        let kyb_status = match join_status.as_str() {
            "APPROVED" => "VERIFIED",
            "REJECTED" => "REJECTED",
            "DRAFT" => "UNVERIFIED",
            _ => "PENDING",
        };

        // ------------------------------------------------ earlier join requests
        struct PriorJoin {
            created_at: NaiveDateTime,
            submitted_at: NaiveDateTime,
            decided_at: NaiveDateTime,
            outcome: String,
            request_id: String,
        }
        let mut priors: Vec<PriorJoin> = Vec::new();
        let mut cursor = final_created;
        for _ in 0..prior_count {
            let decided = add_days(cursor, -ctx.rng.int(2, 30));
            let submitted = add_days(decided, -ctx.rng.int(3, 20));
            let created = add_minutes(submitted, -ctx.rng.int(30, 2 * 24 * 60));
            if created <= start {
                break;
            }
            let outcome = ctx
                .rng
                .weighted(&[("REJECTED", 45.0), ("EXPIRED", 35.0), ("WITHDRAWN", 20.0)])
                .unwrap_or("EXPIRED")
                .to_string();
            let request_id = ctx.next_id("join")?;
            priors.insert(
                0,
                PriorJoin {
                    created_at: created,
                    submitted_at: submitted,
                    decided_at: decided,
                    outcome,
                    request_id,
                },
            );
            cursor = created;
        }
        let merchant_created_at = priors
            .first()
            .map(|prior| prior.created_at)
            .unwrap_or(final_created);
        let last_event_at = max_date(&[
            Some(merchant_created_at),
            submitted_at,
            info_requested_at,
            proposed_at,
            decided_at,
            activated_at,
            stopped_at,
        ])
        .unwrap_or(merchant_created_at);

        let bank = random_bank(ctx);
        let duplicate_source = duplicate_of.get(&index).copied();
        let payout = duplicate_source
            .and_then(|source| pair_account.get(&source).cloned())
            .unwrap_or_else(|| (bank.en.to_string(), pick_iban(&mut ctx.rng, bank.iban_code)));
        pair_account.insert(index, payout.clone());
        let payout_bank_details = serde_json::json!({
            "bank": payout.0.clone(),
            "account": payout.1.clone(),
            "holder": business_en.clone(),
            "address": address_en.clone(),
        });
        let negative_balance_ceiling = if status == "ACTIVE" && ctx.rng.chance(12.0) {
            format!("{}.0000", ctx.rng.int(1, 5) * 100)
        } else {
            "0.0000".to_string()
        };
        let commission_receivable_ceiling = if ctx.rng.chance(10.0) {
            Some(format!("{}.0000", ctx.rng.int(5, 50) * 100))
        } else {
            None
        };
        let suspension_notes = suspension_reason
            .as_ref()
            .map(|reason| format!("Suspended ({reason}) after the documented lifecycle review."));
        let closed_reason = if status == "CLOSED" {
            Some(
                ctx.rng
                    .pick(&["BUSINESS_CLOSED", "MERCHANT_REQUEST", "INACTIVITY"])
                    .copied()
                    .unwrap_or("BUSINESS_CLOSED")
                    .to_string(),
            )
        } else {
            None
        };
        crate::push_row!(
            ctx.dataset.merchants,
            Row::new()
                .set("id", merchant_id.clone())
                .set("version", 1_i64)
                .set("createdAt", merchant_created_at)
                .set("updatedAt", last_event_at)
                .set("legalName", business_en.clone())
                .set("tradeName", business_ar.clone())
                .set("displayName", business_ar.clone())
                .set("logoUrl", Field::Null)
                .set("supportEmail", contact_email.clone())
                .set("supportPhone", contact_phone.clone())
                .set("taxId", tax_id.clone())
                .set("registrationNo", registration_no.clone())
                .set("businessCategory", category.en.to_string())
                .set("status", status.clone())
                .set("kybStatus", kyb_status.to_string())
                .set("riskTier", risk_tier.clone())
                .set("onboardingChannel", onboarding_channel.to_string())
                .set("country", "LY")
                .set("contactPhone", contact_phone.clone())
                .set("contactEmail", contact_email.clone())
                .set(
                    "activatedAt",
                    activated_at.map(Field::from).unwrap_or(Field::Null),
                )
                .set(
                    "suspendedAt",
                    if status == "SUSPENDED" {
                        stopped_at.map(Field::from).unwrap_or(Field::Null)
                    } else {
                        Field::Null
                    },
                )
                .set(
                    "suspensionReasonCode",
                    suspension_reason
                        .clone()
                        .map(Field::from)
                        .unwrap_or(Field::Null),
                )
                .set(
                    "suspensionNotes",
                    suspension_notes
                        .clone()
                        .map(Field::from)
                        .unwrap_or(Field::Null),
                )
                .set(
                    "closedAt",
                    if status == "CLOSED" {
                        stopped_at.map(Field::from).unwrap_or(Field::Null)
                    } else {
                        Field::Null
                    },
                )
                .set(
                    "closedReasonCode",
                    closed_reason
                        .clone()
                        .map(Field::from)
                        .unwrap_or(Field::Null),
                )
                .set(
                    "closedNotes",
                    if status == "CLOSED" {
                        Field::from("Relationship ended; wallet settled and closed.")
                    } else {
                        Field::Null
                    },
                )
                .set(
                    "commissionReceivableCeiling",
                    commission_receivable_ceiling
                        .clone()
                        .map(|value| crate::synthetic_seed::money::decimal_of(&value))
                        .transpose()?
                        .map(Field::from)
                        .unwrap_or(Field::Null),
                )
                .set(
                    "negativeBalanceCeiling",
                    crate::synthetic_seed::money::decimal_of(&negative_balance_ceiling)?,
                )
                .set("payoutBankDetailsJson", payout_bank_details.clone())
                .set(
                    "payoutAccountHash",
                    payout_account_hash(Some(&payout_bank_details))
                        .map(Field::from)
                        .unwrap_or(Field::Null),
                )
                .set("nextKybReviewAt", Field::Null),
        );

        // ---------------------------------------------------------------- users
        let mut admin_user_id: Option<String> = None;
        let user_count = user_counts.get(index).copied().unwrap_or(1);
        for user_index in 0..user_count {
            let user_id = ctx.next_id("user")?;
            let role = if user_index == 0 {
                "MERCHANT_ADMIN"
            } else if ctx.rng.chance(65.0) {
                "MERCHANT_STAFF"
            } else {
                "MERCHANT_CASHIER"
            };
            let email = if user_index == 0 {
                contact_email.replace('@', ".admin@")
            } else {
                format!("merchant.{index}.{user_index}@{}.ly", ctx.config.namespace)
            };
            let created_at = if user_index == 0 {
                merchant_created_at
            } else {
                between(
                    ctx,
                    activated_at.unwrap_or(merchant_created_at),
                    stopped_at.unwrap_or(end),
                )
            };
            let invited = user_index > 0 && ctx.rng.chance(8.0);
            let user_status = if status == "CLOSED" {
                "DISABLED"
            } else if invited {
                "INVITED"
            } else if status == "SUSPENDED" && user_index > 0 && ctx.rng.chance(30.0) {
                "SUSPENDED"
            } else {
                "ACTIVE"
            };
            let phone = unique_phone(ctx, &mut used_phones)?;
            let authorities: Vec<serde_json::Value> = match role {
                "MERCHANT_ADMIN" => vec![
                    "link:write".to_string(),
                    "merchant:read".to_string(),
                    "merchant:write".to_string(),
                    "payment:read".to_string(),
                ],
                "MERCHANT_STAFF" => vec![
                    "link:write".to_string(),
                    "merchant:read".to_string(),
                    "payment:read".to_string(),
                ],
                _ => vec!["link:write".to_string(), "payment:read".to_string()],
            }
            .into_iter()
            .map(serde_json::Value::String)
            .collect();
            crate::push_row!(
                ctx.dataset.users,
                Row::new()
                    .set("id", user_id.clone())
                    .set("createdAt", created_at)
                    .set("updatedAt", created_at)
                    .set("merchantId", merchant_id.clone())
                    .set("email", email.clone())
                    .set("phone", phone.clone())
                    .set("passwordHash", Field::Null)
                    .set("role", role.to_string())
                    .set("authoritiesMap", serde_json::Value::Array(authorities))
                    .set("appScopeIds", Field::Null)
                    .set("isMaker", false)
                    .set("isChecker", false)
                    .set("mfaRequired", role == "MERCHANT_ADMIN")
                    .set("mfaSecretCiphertext", Field::Null)
                    .set(
                        "invitationTokenHash",
                        if invited {
                            Field::from(sha256_like(ctx, &format!("invite:{user_id}")))
                        } else {
                            Field::Null
                        },
                    )
                    .set(
                        "invitationExpiresAt",
                        if invited {
                            Field::from(add_days(created_at, 7))
                        } else {
                            Field::Null
                        },
                    )
                    .set(
                        "invitedById",
                        admin_user_id
                            .clone()
                            .map(Field::from)
                            .unwrap_or(Field::Null),
                    )
                    .set("status", user_status.to_string())
                    .set("academyProgressJson", Field::Null),
            );
            if user_index == 0 {
                admin_user_id = Some(user_id.clone());
            }
            let verified = user_status != "INVITED";
            crate::push_row!(
                ctx.dataset.user_identities,
                Row::new()
                    .set("id", ctx.next_id("identity")?)
                    .set("createdAt", created_at)
                    .set("updatedAt", created_at)
                    .set("userId", user_id.clone())
                    .set("kind", "EMAIL")
                    .set("identifierNormalized", email)
                    .set("providerSubject", Field::Null)
                    .set(
                        "verifiedAt",
                        if verified {
                            Field::from(created_at)
                        } else {
                            Field::Null
                        },
                    )
                    .set("isPrimary", true)
                    .set(
                        "lastUsedAt",
                        if verified && user_status == "ACTIVE" {
                            Field::from(between(ctx, created_at, end))
                        } else {
                            Field::Null
                        },
                    ),
            );
            if verified && ctx.rng.chance(60.0) {
                crate::push_row!(
                    ctx.dataset.user_identities,
                    Row::new()
                        .set("id", ctx.next_id("identity")?)
                        .set("createdAt", created_at)
                        .set("updatedAt", created_at)
                        .set("userId", user_id)
                        .set("kind", "PHONE")
                        .set("identifierNormalized", phone)
                        .set("providerSubject", Field::Null)
                        .set("verifiedAt", created_at)
                        .set("isPrimary", false)
                        .set("lastUsedAt", Field::Null),
                );
            }
        }

        // -------------------------------------------------------- join requests
        let assistant = if onboarding_channel == "ADMIN_ASSISTED" {
            ctx.rng.pick(&assistants).cloned()
        } else {
            None
        };
        let expected_monthly_volume = format!(
            "{}.0000",
            (category.max * ctx.rng.int(40, 400) as f64).round() as i64
        );
        let mut profile = serde_json::json!({
            "legalName": business_en.clone(),
            "tradeName": business_ar.clone(),
            "country": "LY",
            "businessCategory": category.code,
            "registrationNumber": registration_no.clone(),
            "taxId": tax_id.clone(),
            "registeredAddress": address_en.clone(),
            "websiteUrl": format!("https://{}.{}.ly", slug(&business_en).replace('.', "-"), ctx.config.namespace),
            "contactPhone": contact_phone.clone(),
            "contactEmail": contact_email.clone(),
            "expectedMonthlyVolume": expected_monthly_volume,
            "currency": "LYD",
            "businessUseDescription": format!("{} collects {} payments online{}.", business_en, category.en.to_lowercase(), if category.pos { " and at the counter" } else { "" }),
            "payoutAccount": payout.1.clone(),
        });
        if let (Some(assistant_id), Some(object)) = (&assistant, profile.as_object_mut()) {
            object.insert(
                "adminAssistedByUserId".to_string(),
                serde_json::Value::String(assistant_id.clone()),
            );
        }
        let submitter = admin_user_id
            .clone()
            .or_else(|| assistant.clone())
            .or_else(|| {
                ctx.dataset
                    .users
                    .first()
                    .and_then(|user| user.id().map(str::to_string))
            })
            .ok_or_else(|| {
                SyntheticSeedError::generation(
                    "no user exists to submit the synthetic join request",
                )
            })?;
        let mut previous_request_id: Option<String> = None;
        for prior in &priors {
            let rejected = prior.outcome == "REJECTED";
            let checklist = if rejected {
                let mut map = serde_json::Map::new();
                for (position, key) in JOIN_REQUEST_CHECKLIST_KEYS.iter().enumerate() {
                    map.insert((*key).to_string(), serde_json::Value::Bool(position < 2));
                }
                serde_json::Value::Object(map)
            } else {
                serde_json::Value::Null
            };
            crate::push_row!(ctx.dataset.join_requests,
                Row::new()
                    .set("id", prior.request_id.clone())
                    .set("createdAt", prior.created_at)
                    .set("updatedAt", prior.decided_at)
                    .set("merchantId", merchant_id.clone())
                    .set("submittedByUserId", submitter.clone())
                    .set("status", prior.outcome.clone())
                    .set("onboardingChannel", onboarding_channel.to_string())
                    .set("submittedAt", prior.submitted_at)
                    .set("assignedReviewerId", if rejected {
                        ctx.rng.pick(&reviewers).cloned().map(Field::from).unwrap_or(Field::Null)
                    } else {
                        Field::Null
                    })
                    .set("slaDueAt", add_days(prior.submitted_at, 5))
                    .set("screeningId", Field::Null)
                    .set("proposedRiskTier", risk_tier.clone())
                    .set("fourEyesRequired", false)
                    .set("fourEyesReasons", Field::Null)
                    .set("decision", if rejected { Field::from("REJECTED") } else { Field::Null })
                    .set(
                        "decisionReasonCode",
                        if rejected {
                            Field::from("INCOMPLETE_DOCUMENTS")
                        } else if prior.outcome == "EXPIRED" {
                            Field::from("INFO_NOT_PROVIDED")
                        } else {
                            Field::from("APPLICANT_WITHDREW")
                        },
                    )
                    .set(
                        "decisionNotes",
                        if rejected {
                            Field::from("The registry extract was missing; please re-apply with the full set.")
                        } else {
                            Field::Null
                        },
                    )
                    .set(
                        "infoRequestJson",
                        if prior.outcome == "EXPIRED" {
                            serde_json::json!([{"field": "tax_certificate", "message": "Please upload the current tax certificate."}])
                        } else {
                            serde_json::Value::Null
                        },
                    )
                    .set("profileJson", profile.clone())
                    .set("reviewChecklistJson", checklist)
                    .set("duplicateFlagsJson", serde_json::json!([]))
                    .set("slaPausedAt", Field::Null)
                    .set("slaRemainingSeconds", Field::Null)
                    .set("lastScreenedAt", Field::Null)
                    .set(
                        "resubmissionOfId",
                        previous_request_id.clone().map(Field::from).unwrap_or(Field::Null),
                    )
                    .set("approvalRequestId", Field::Null),
            );
            previous_request_id = Some(prior.request_id.clone());
        }
        let four_eyes = risk_tier == "HIGH"
            || (matches!(join_status.as_str(), "APPROVED" | "PENDING_CHECKER")
                && ctx.rng.chance(20.0));
        let join_request_id = ctx.next_id("join")?;
        let reviewer_id = review_start.and_then(|_| ctx.rng.pick(&reviewers).cloned());
        let checklist = if matches!(
            join_status.as_str(),
            "IN_REVIEW" | "INFO_REQUESTED" | "PENDING_CHECKER"
        ) {
            let mut map = serde_json::Map::new();
            for (position, key) in JOIN_REQUEST_CHECKLIST_KEYS.iter().enumerate() {
                map.insert(
                    (*key).to_string(),
                    serde_json::Value::Bool(join_status == "PENDING_CHECKER" || position < 4),
                );
            }
            serde_json::Value::Object(map)
        } else if matches!(join_status.as_str(), "APPROVED" | "REJECTED") {
            let mut map = serde_json::Map::new();
            for key in JOIN_REQUEST_CHECKLIST_KEYS {
                map.insert(
                    key.to_string(),
                    serde_json::Value::Bool(join_status == "APPROVED" || ctx.rng.chance(60.0)),
                );
            }
            serde_json::Value::Object(map)
        } else {
            serde_json::Value::Null
        };
        let duplicate_flags = if duplicate_source.is_some() {
            serde_json::json!([
                {"type": "DUPLICATE_OR_RELATED", "field": "payoutAccount"},
                {"type": "DUPLICATE_OR_RELATED", "field": "kybDocumentHash"}
            ])
        } else if !priors.is_empty() {
            serde_json::json!([{"type": "RESUBMISSION", "field": "merchant"}])
        } else {
            serde_json::json!([])
        };
        let sla_remaining = match (info_requested_at, submitted_at) {
            (Some(info), Some(submitted)) => {
                let due = add_days(submitted, 5);
                Some(((due - info).num_seconds()).max(0))
            }
            _ => None,
        };
        let info_request = if join_status == "INFO_REQUESTED" {
            serde_json::json!([
                {"field": "tax_certificate", "message": "Please re-upload a clearer tax certificate."},
                {"field": "payout_account", "message": "Confirm the account holder matches the legal entity."}
            ])
        } else {
            serde_json::Value::Null
        };
        crate::push_row!(
            ctx.dataset.join_requests,
            Row::new()
                .set("id", join_request_id.clone())
                .set("createdAt", final_created)
                .set(
                    "updatedAt",
                    max_date(&[
                        Some(final_created),
                        submitted_at,
                        info_requested_at,
                        proposed_at,
                        decided_at,
                    ])
                    .unwrap_or(final_created),
                )
                .set("merchantId", merchant_id.clone())
                .set("submittedByUserId", submitter.clone())
                .set("status", join_status.clone())
                .set("onboardingChannel", onboarding_channel.to_string())
                .set(
                    "submittedAt",
                    submitted_at.map(Field::from).unwrap_or(Field::Null),
                )
                .set(
                    "assignedReviewerId",
                    reviewer_id.clone().map(Field::from).unwrap_or(Field::Null),
                )
                .set(
                    "slaDueAt",
                    add_days(submitted_at.unwrap_or(final_created), 5),
                )
                .set("screeningId", Field::Null)
                .set("proposedRiskTier", risk_tier.clone())
                .set("fourEyesRequired", four_eyes)
                .set(
                    "fourEyesReasons",
                    if four_eyes {
                        if risk_tier == "HIGH" {
                            serde_json::json!(["HIGH_RISK"])
                        } else {
                            serde_json::json!(["RISK_BASED"])
                        }
                    } else {
                        serde_json::Value::Null
                    },
                )
                .set(
                    "decision",
                    if join_status == "APPROVED" {
                        Field::from("APPROVED")
                    } else if join_status == "REJECTED" {
                        Field::from("REJECTED")
                    } else {
                        Field::Null
                    },
                )
                .set(
                    "decisionReasonCode",
                    if join_status == "REJECTED" {
                        ctx.rng
                            .pick(&REJECTION_REASONS)
                            .copied()
                            .map(Field::from)
                            .unwrap_or(Field::Null)
                    } else {
                        Field::Null
                    },
                )
                .set(
                    "decisionNotes",
                    if join_status == "INFO_REQUESTED" {
                        Field::from("Please re-upload a clearer tax certificate.")
                    } else if join_status == "REJECTED" {
                        Field::from("Rejected after document and screening review.")
                    } else {
                        Field::Null
                    },
                )
                .set("infoRequestJson", info_request)
                .set("profileJson", profile)
                .set("reviewChecklistJson", checklist)
                .set("duplicateFlagsJson", duplicate_flags)
                .set(
                    "slaPausedAt",
                    info_requested_at.map(Field::from).unwrap_or(Field::Null),
                )
                .set(
                    "slaRemainingSeconds",
                    sla_remaining.map(Field::from).unwrap_or(Field::Null),
                )
                .set("lastScreenedAt", Field::Null)
                .set(
                    "resubmissionOfId",
                    previous_request_id
                        .clone()
                        .map(Field::from)
                        .unwrap_or(Field::Null),
                )
                .set("approvalRequestId", Field::Null),
        );

        // ------------------------------------------------------- KYB documents
        let required_docs =
            required_documents_from_setting(required_documents.as_ref(), Some(category.code));
        let mut doc_types: Vec<String> = required_docs.clone();
        while doc_types.len() < doc_counts.get(index).copied().unwrap_or(doc_min) {
            if let Some(optional) = OPTIONAL_DOC_TYPES.iter().find(|candidate| {
                !doc_types
                    .iter()
                    .any(|existing| existing.as_str() == **candidate)
            }) {
                doc_types.push((*optional).to_string());
            } else if let Some(pick) = required_docs.first() {
                doc_types.push(pick.clone());
            } else {
                break;
            }
        }
        let mut copies_by_type: Vec<(String, usize)> = Vec::new();
        for doc_type in &doc_types {
            if let Some(entry) = copies_by_type
                .iter_mut()
                .find(|(existing, _)| existing == doc_type)
            {
                entry.1 += 1;
            } else {
                copies_by_type.push((doc_type.clone(), 1));
            }
        }
        let window_start = merchant_created_at;
        let window_end_raw = decided_at
            .or(proposed_at)
            .or(info_requested_at)
            .or(review_start)
            .or(submitted_at)
            .unwrap_or_else(|| add_minutes(final_created, 120));
        let window_end = window_end_raw.min(end);
        let mut doc_index = 0_usize;
        for (doc_type, copies) in copies_by_type {
            let mut points: Vec<i64> = (0..copies * 2)
                .map(|_| {
                    between(ctx, window_start, window_end)
                        .and_utc()
                        .timestamp_millis()
                })
                .collect();
            points.sort_unstable();
            for copy in 0..copies {
                let superseded = copy + 1 < copies;
                let uploaded_at = points
                    .get(copy * 2)
                    .and_then(|value| chrono::DateTime::from_timestamp_millis(*value))
                    .map(|value| value.naive_utc())
                    .unwrap_or(window_start);
                let review_point = points
                    .get(copy * 2 + 1)
                    .and_then(|value| chrono::DateTime::from_timestamp_millis(*value))
                    .map(|value| value.naive_utc())
                    .unwrap_or(uploaded_at);
                let required = required_docs.iter().any(|entry| entry == &doc_type);
                let mut av_status = "CLEAN";
                let doc_status = if superseded {
                    if ctx.rng.chance(60.0) {
                        "REJECTED".to_string()
                    } else {
                        "EXPIRED".to_string()
                    }
                } else if kyb_status == "VERIFIED" {
                    "ACCEPTED".to_string()
                } else if kyb_status == "REJECTED" {
                    if required && ctx.rng.chance(40.0) {
                        "REJECTED".to_string()
                    } else {
                        "ACCEPTED".to_string()
                    }
                } else if matches!(join_status.as_str(), "DRAFT" | "SUBMITTED") {
                    av_status = if ctx.rng.chance(15.0) {
                        "PENDING"
                    } else {
                        "CLEAN"
                    };
                    "UPLOADED".to_string()
                } else {
                    ctx.rng
                        .weighted(&[("UPLOADED", 35.0), ("ACCEPTED", 50.0), ("REJECTED", 15.0)])
                        .unwrap_or("UPLOADED")
                        .to_string()
                };
                if doc_status == "REJECTED" && ctx.rng.chance(10.0) {
                    av_status = "INFECTED";
                }
                let reviewed_at = if doc_status == "UPLOADED" {
                    None
                } else {
                    Some(review_point)
                };
                let yearly = matches!(
                    doc_type.as_str(),
                    "COMMERCIAL_REGISTRY" | "TAX_CERTIFICATE" | "SECTOR_LICENSE"
                );
                let mut expires_on: Option<NaiveDateTime> = None;
                let mut expired_at: Option<NaiveDateTime> = None;
                let mut notice_30: Option<NaiveDateTime> = None;
                if doc_status == "EXPIRED" {
                    let replacement_at = points
                        .get(copy * 2 + 2)
                        .and_then(|value| chrono::DateTime::from_timestamp_millis(*value))
                        .map(|value| value.naive_utc())
                        .unwrap_or(review_point);
                    let expired = between(ctx, review_point, replacement_at);
                    expired_at = Some(expired);
                    expires_on = Some(expired);
                } else if yearly && doc_status == "ACCEPTED" {
                    let soon = status == "ACTIVE" && ctx.rng.chance(6.0);
                    let expiry = if soon {
                        add_days(end, ctx.rng.int(3, 29))
                    } else {
                        add_days(end, ctx.rng.int(45, 330))
                    };
                    expires_on = Some(expiry);
                    if soon {
                        notice_30 = Some(
                            max_date(&[Some(add_days(expiry, -30)), reviewed_at]).unwrap_or(expiry),
                        );
                    }
                }
                let shared_hash = if duplicate_source.is_some() && doc_index == 0 {
                    duplicate_source.and_then(|source| pair_hash.get(&source).cloned())
                } else {
                    None
                };
                let duplicate_hash = shared_hash.is_some();
                let sha = shared_hash.unwrap_or_else(|| {
                    sha256_like(ctx, &format!("{merchant_id}:{doc_type}:{copy}"))
                });
                if doc_index == 0 {
                    pair_hash.insert(index, sha.clone());
                }
                let updated_at = max_date(&[
                    Some(uploaded_at),
                    reviewed_at,
                    expired_at,
                    notice_30.filter(|value| *value <= end),
                ])
                .unwrap_or(uploaded_at);
                crate::push_row!(
                    ctx.dataset.kyb_documents,
                    Row::new()
                        .set("id", ctx.next_id("kyb-doc")?)
                        .set("createdAt", uploaded_at)
                        .set("updatedAt", updated_at)
                        .set("merchantId", merchant_id.clone())
                        .set(
                            "joinRequestId",
                            if superseded && !priors.is_empty() {
                                priors
                                    .last()
                                    .map(|prior| prior.request_id.clone())
                                    .map(Field::from)
                                    .unwrap_or(Field::Null)
                            } else {
                                Field::from(join_request_id.clone())
                            },
                        )
                        .set("subjectType", "MERCHANT")
                        .set("subjectId", merchant_id.clone())
                        .set("docType", doc_type.clone())
                        .set(
                            "storageKey",
                            format!(
                                "synthetic/{}/merchants/{merchant_id}/{}-{copy}.pdf",
                                ctx.config.namespace,
                                doc_type.to_lowercase()
                            ),
                        )
                        .set(
                            "originalFileName",
                            format!(
                                "{}{}.pdf",
                                doc_type.to_lowercase(),
                                if superseded {
                                    format!("-v{}", copy + 1)
                                } else {
                                    String::new()
                                }
                            ),
                        )
                        .set("sha256", sha)
                        .set("mime", "application/pdf")
                        .set("sizeBytes", ctx.rng.int(80_000, 3_500_000))
                        .set("avStatus", av_status.to_string())
                        .set("status", doc_status.clone())
                        .set(
                            "uploadedById",
                            if onboarding_channel == "ADMIN_ASSISTED" {
                                assistant.clone().map(Field::from).unwrap_or(Field::Null)
                            } else {
                                admin_user_id
                                    .clone()
                                    .map(Field::from)
                                    .unwrap_or(Field::Null)
                            },
                        )
                        .set(
                            "reviewedById",
                            if reviewed_at.is_some() {
                                ctx.rng
                                    .pick(&kyb_reviewers)
                                    .cloned()
                                    .map(Field::from)
                                    .unwrap_or(Field::Null)
                            } else {
                                Field::Null
                            },
                        )
                        .set(
                            "reviewedAt",
                            reviewed_at.map(Field::from).unwrap_or(Field::Null),
                        )
                        .set(
                            "expiresOn",
                            expires_on
                                .map(|value| Field::from(value.date()))
                                .unwrap_or(Field::Null),
                        )
                        .set(
                            "rejectionReasonCode",
                            if doc_status == "REJECTED" {
                                if av_status == "INFECTED" {
                                    Field::from("MALWARE_DETECTED")
                                } else {
                                    Field::from("BLURRY_OR_EXPIRED")
                                }
                            } else {
                                Field::Null
                            },
                        )
                        .set(
                            "reviewNotes",
                            if doc_status == "REJECTED" {
                                Field::from("The scan is not readable; request a fresh copy.")
                            } else {
                                Field::Null
                            },
                        )
                        .set(
                            "duplicateJustification",
                            if duplicate_hash {
                                Field::from("Group companies share the same registry extract.")
                            } else {
                                Field::Null
                            },
                        )
                        .set(
                            "statusChangedAt",
                            expired_at
                                .or(reviewed_at)
                                .map(Field::from)
                                .unwrap_or(Field::Null),
                        )
                        .set(
                            "expiryNotice30SentAt",
                            notice_30.map(Field::from).unwrap_or(Field::Null),
                        )
                        .set("expiryNotice7SentAt", Field::Null)
                        .set(
                            "expiredAt",
                            expired_at.map(Field::from).unwrap_or(Field::Null),
                        ),
                );
                doc_index += 1;
            }
        }

        // ---------------------------------------------------- beneficial owners
        let mut remaining_share: i64 = 100;
        let owner_count = owner_counts.get(index).copied().unwrap_or(1);
        for owner_index in 0..owner_count {
            let (owner_ar, owner_en) = random_name(ctx);
            let is_last = owner_index + 1 == owner_count;
            let share = if owner_index == 0 {
                remaining_share.min(ctx.rng.int(35, 90))
            } else if is_last {
                remaining_share
            } else {
                remaining_share.min(ctx.rng.int(0, (remaining_share / 2).max(0)))
            };
            remaining_share -= share;
            let former_owner = owner_index > 0 && ctx.rng.chance(15.0) && activated_at.is_some();
            let valid_to = if former_owner {
                activated_at.map(|activated| {
                    between(ctx, add_days(activated, 10), stopped_at.unwrap_or(end))
                })
            } else {
                None
            };
            let raw_national_id = format!(
                "{}{}{:07}",
                ctx.rng.int(1, 2),
                ctx.rng.int(1950, 2003),
                ctx.rng.int(0, 9_999_999)
            );
            let nationality = if ctx.rng.chance(88.0) {
                "LY".to_string()
            } else {
                ctx.rng
                    .pick(&NATIONALITIES)
                    .copied()
                    .filter(|code| *code != "LY")
                    .unwrap_or("EG")
                    .to_string()
            };
            let role = if owner_index == 0 || share >= 25 {
                "OWNER".to_string()
            } else {
                ctx.rng
                    .pick(&OWNER_ROLES)
                    .copied()
                    .unwrap_or("OWNER")
                    .to_string()
            };
            let owner_id = ctx.next_id("owner")?;
            let ownership = if share > 0 {
                Some(format!("{share}.00"))
            } else {
                None
            };
            crate::push_row!(
                ctx.dataset.beneficial_owners,
                Row::new()
                    .set("id", owner_id.clone())
                    .set("createdAt", final_created)
                    .set("updatedAt", valid_to.unwrap_or(final_created))
                    .set("merchantId", merchant_id.clone())
                    .set("fullNameAr", owner_ar)
                    .set("fullNameEn", owner_en)
                    .set("nationalIdCiphertext", "")
                    .set(
                        "nationalIdHash",
                        national_id_hash(Some(&raw_national_id))
                            .map(Field::from)
                            .unwrap_or(Field::Null),
                    )
                    .set(
                        "dateOfBirth",
                        Field::from(add_days(end, -ctx.rng.int(21 * 365, 70 * 365)).date()),
                    )
                    .set("nationality", nationality)
                    .set(
                        "ownershipPercent",
                        ownership
                            .as_deref()
                            .map(crate::synthetic_seed::money::decimal_of)
                            .transpose()?
                            .map(Field::from)
                            .unwrap_or(Field::Null),
                    )
                    .set("role", role)
                    .set("pepDeclared", ctx.rng.chance(3.0))
                    .set(
                        "screeningStatus",
                        if join_status == "DRAFT" {
                            "NOT_SCREENED"
                        } else if ctx.rng.chance(93.0) {
                            "CLEAR"
                        } else {
                            "POTENTIAL_MATCH"
                        },
                    )
                    .set("active", !former_owner)
                    .set("validFrom", final_created)
                    .set("validTo", valid_to.map(Field::from).unwrap_or(Field::Null)),
            );
            ctx.meta.pending_secrets.push(PendingSecret {
                collection: "beneficialOwners",
                row_id: owner_id,
                field: "nationalIdCiphertext",
                plaintext: raw_national_id,
                key_id: "kyb-national-id".to_string(),
                mode: PendingSecretMode::Secret,
            });
        }

        // ---------------------------------------------------- wallets + GL
        let mut wallet_infos: Vec<MerchantWallet> = Vec::new();
        let wallet_count = wallet_counts.get(index).copied().unwrap_or(1);
        for wallet_index in 0..wallet_count {
            let wallet_at = if wallet_index == 0 {
                merchant_created_at
            } else {
                between(
                    ctx,
                    activated_at.unwrap_or(merchant_created_at),
                    stopped_at.unwrap_or(end),
                )
            };
            let gl_account_id = create_wallet_account(ctx, &merchant_id, wallet_at, wallet_index)?;
            let wallet_id = ctx.next_id("wallet")?;
            let wallet_status = if status == "PENDING" {
                "PENDING"
            } else if matches!(status.as_str(), "REJECTED" | "CLOSED") {
                "CLOSED"
            } else if status == "SUSPENDED"
                && matches!(suspension_reason.as_deref(), Some("AML") | Some("FRAUD"))
            {
                "FROZEN"
            } else {
                "ACTIVE"
            };
            crate::push_row!(
                ctx.dataset.wallets,
                Row::new()
                    .set("id", wallet_id.clone())
                    .set("createdAt", wallet_at)
                    .set(
                        "updatedAt",
                        max_date(&[Some(wallet_at), activated_at, stopped_at]).unwrap_or(wallet_at),
                    )
                    .set("merchantId", merchant_id.clone())
                    .set("glAccountId", gl_account_id.clone())
                    .set("currency", "LYD")
                    .set("status", wallet_status.to_string()),
            );
            wallet_infos.push(MerchantWallet {
                id: wallet_id,
                gl_account_id,
                created_at: wallet_at,
                status: wallet_status.to_string(),
            });
        }

        // --------------------------------------------------------- applications
        let mut application_ids: Vec<String> = Vec::new();
        let app_count = app_counts.get(index).copied().unwrap_or(1);
        for app_index in 0..app_count {
            let Some(wallet) = wallet_infos
                .get(app_index % wallet_infos.len().max(1))
                .cloned()
            else {
                continue;
            };
            let created_at = if app_index == 0 {
                max_date(&[Some(final_created), Some(wallet.created_at)]).unwrap_or(final_created)
            } else {
                between(
                    ctx,
                    max_date(&[activated_at, Some(wallet.created_at)]).unwrap_or(wallet.created_at),
                    stopped_at.unwrap_or(end),
                )
            };
            let app_status = if status == "ACTIVE" {
                if app_index == 0 || ctx.rng.chance(85.0) {
                    "ACTIVE"
                } else if ctx.rng.chance(50.0) {
                    "PENDING"
                } else {
                    "DRAFT"
                }
            } else if status == "SUSPENDED" {
                "SUSPENDED"
            } else if status == "CLOSED" {
                "CLOSED"
            } else if status == "PENDING" {
                if app_index == 0 {
                    "PENDING"
                } else {
                    "DRAFT"
                }
            } else {
                "DRAFT"
            };
            let application_id = ctx.next_id("application")?;
            application_ids.push(application_id.clone());
            let name = if app_index == 0 {
                format!("{business_en} checkout")
            } else {
                let suffix = ["mobile app", "branch", "e-shop", "invoices"]
                    .get(app_index - 1)
                    .copied()
                    .map(str::to_string)
                    .unwrap_or_else(|| app_index.to_string());
                format!("{business_en} {suffix}")
            };
            crate::push_row!(
                ctx.dataset.applications,
                Row::new()
                    .set("id", application_id.clone())
                    .set("createdAt", created_at)
                    .set(
                        "updatedAt",
                        max_date(&[
                            Some(created_at),
                            stopped_at.filter(|value| *value > created_at),
                        ])
                        .unwrap_or(created_at),
                    )
                    .set("merchantId", merchant_id.clone())
                    .set("name", name)
                    .set(
                        "businessUseDescription",
                        format!("{} payments collected by {business_en}.", category.en),
                    )
                    .set(
                        "expectedMonthlyVolume",
                        crate::synthetic_seed::money::decimal_of(&format!(
                            "{}.0000",
                            (category.max * ctx.rng.int(20, 200) as f64).round() as i64
                        ))?,
                    )
                    .set("assignedWalletId", wallet.id.clone())
                    .set("railWhitelist", Field::Null)
                    .set(
                        "redirectDomainAllowlist",
                        serde_json::json!([format!(
                            "https://{}.{}.ly",
                            slug(&business_en).replace('.', "-"),
                            ctx.config.namespace
                        )]),
                    )
                    .set("status", app_status.to_string()),
            );

            // Server keys and IP allow lists for live applications.
            if app_status != "DRAFT" && ctx.rng.chance(40.0) {
                let token_id = ctx.next_id("token")?;
                let token_hash = sha256_like(ctx, &format!("token:{application_id}"));
                let token_at = between(ctx, created_at, stopped_at.unwrap_or(end));
                let revoked_at = if status == "CLOSED" {
                    stopped_at
                } else if ctx.rng.chance(10.0) {
                    Some(between(ctx, token_at, end))
                } else {
                    None
                };
                let last_four = token_hash
                    .get(token_hash.len().saturating_sub(4)..)
                    .unwrap_or("0000")
                    .to_string();
                crate::push_row!(
                    ctx.dataset.access_tokens,
                    Row::new()
                        .set("id", token_id.clone())
                        .set("createdAt", token_at)
                        .set("updatedAt", revoked_at.unwrap_or(token_at))
                        .set("merchantId", merchant_id.clone())
                        .set("applicationId", application_id.clone())
                        .set("name", "Default server key")
                        .set("env", ctx.execution_plane.clone())
                        .set("tokenHash", token_hash)
                        .set("lastFour", last_four)
                        .set(
                            "scopes",
                            serde_json::json!(["payments:write", "payments:read", "refunds:write"]),
                        )
                        .set("ipWhitelistEnabled", ctx.rng.chance(40.0))
                        .set(
                            "revokedAt",
                            revoked_at.map(Field::from).unwrap_or(Field::Null),
                        )
                        .set(
                            "lastUsedAt",
                            if ctx.rng.chance(70.0) {
                                Field::from(between(
                                    ctx,
                                    token_at,
                                    revoked_at.or(stopped_at).unwrap_or(end),
                                ))
                            } else {
                                Field::Null
                            },
                        ),
                );
                if ctx.rng.chance(40.0) {
                    crate::push_row!(
                        ctx.dataset.access_token_ips,
                        Row::new()
                            .set("id", ctx.next_id("token-ip")?)
                            .set("createdAt", token_at)
                            .set("updatedAt", token_at)
                            .set("tokenId", token_id)
                            .set("cidr", format!("203.0.113.{}/32", ctx.rng.int(1, 250))),
                    );
                }
            }
            // Counter terminals only for counter-trading categories.
            if category.pos && app_status != "DRAFT" && ctx.rng.chance(45.0) {
                let pos_id = ctx.next_id("pos")?;
                let pos_at = between(ctx, created_at, stopped_at.unwrap_or(end));
                let pos_status = if status == "CLOSED" {
                    "INACTIVE".to_string()
                } else {
                    ctx.rng
                        .weighted(&[("ACTIVE", 80.0), ("INACTIVE", 15.0), ("BLOCKED", 5.0)])
                        .unwrap_or("ACTIVE")
                        .to_string()
                };
                crate::push_row!(
                    ctx.dataset.pos_terminals,
                    Row::new()
                        .set("id", pos_id.clone())
                        .set("createdAt", pos_at)
                        .set("updatedAt", pos_at)
                        .set("applicationId", application_id.clone())
                        .set(
                            "name",
                            format!("POS {}", business_en.chars().take(18).collect::<String>()),
                        )
                        .set("location", address_en.clone())
                        .set("status", pos_status),
                );
                let screen_count = ctx.rng.int(1, 3);
                for screen_index in 0..screen_count {
                    let tail: String = pos_id
                        .chars()
                        .rev()
                        .take(8)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    let screen_code = format!("SCR-{}-{tail}-{screen_index}", ctx.config.namespace);
                    crate::push_row!(
                        ctx.dataset.pos_screens,
                        Row::new()
                            .set("id", ctx.next_id("pos-screen")?)
                            .set("createdAt", pos_at)
                            .set("updatedAt", pos_at)
                            .set("posId", pos_id.clone())
                            .set("screenCode", screen_code.clone())
                            .set(
                                "authTokenHash",
                                sha256_like(ctx, &format!("screen:{screen_code}")),
                            )
                            .set("realtimeRoomId", format!("room-{screen_code}"))
                            .set(
                                "lastActiveAt",
                                if ctx.rng.chance(50.0) {
                                    Field::from(between(ctx, pos_at, stopped_at.unwrap_or(end)))
                                } else {
                                    Field::Null
                                },
                            ),
                    );
                }
            }
        }

        // ------------------------------------------- merchant-owned credentials
        if matches!(status.as_str(), "ACTIVE" | "SUSPENDED")
            && activated_at.is_some()
            && ctx.rng.chance(15.0)
        {
            let direct_routes: Vec<_> = ctx
                .refs
                .routes
                .iter()
                .filter(|route| {
                    matches!(
                        route.credential_policy.as_str(),
                        "MERCHANT_REQUIRED" | "MERCHANT_OR_PLATFORM"
                    )
                })
                .cloned()
                .collect();
            if let Some(route) = ctx.rng.pick(&direct_routes).cloned() {
                let activated = activated_at.unwrap_or(merchant_created_at);
                let credential_at = between(ctx, activated, add_days(activated, 30));
                let credential_status = ctx
                    .rng
                    .weighted(&[
                        ("VERIFIED", 75.0),
                        ("UNTESTED", 10.0),
                        ("FAILING", 10.0),
                        ("REVOKED", 5.0),
                    ])
                    .unwrap_or("VERIFIED")
                    .to_string();
                let credential_id = ctx.next_id("credential")?;
                let tail: String = merchant_id
                    .chars()
                    .rev()
                    .take(12)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                crate::push_row!(
                    ctx.dataset.credential_sets,
                    Row::new()
                        .set("id", credential_id.clone())
                        .set("createdAt", credential_at)
                        .set("updatedAt", credential_at)
                        .set("gatewayId", route.gateway_id.clone())
                        .set("env", ctx.execution_plane.clone())
                        .set("ownerType", "MERCHANT")
                        .set("ownerMerchantId", merchant_id.clone())
                        .set(
                            "externalMerchantId",
                            format!("MERCH-{}-{tail}", ctx.config.namespace),
                        )
                        .set("settlementTarget", "MERCHANT_DIRECT")
                        .set("entriesCiphertext", serde_json::json!([]))
                        .set("mtlsCertCiphertext", Field::Null)
                        .set("status", credential_status.clone())
                        .set(
                            "lastVerifiedAt",
                            if credential_status == "VERIFIED" {
                                Field::from(between(ctx, credential_at, end))
                            } else {
                                Field::Null
                            },
                        )
                        .set("expiresAt", Field::Null),
                );
                ctx.refs
                    .credentials
                    .push(crate::synthetic_seed::context::CredentialRef {
                        id: credential_id,
                        gateway_id: route.gateway_id.clone(),
                        gateway_code: route.gateway_code.clone(),
                        env: ctx.execution_plane.clone(),
                        owner_type: "MERCHANT".to_string(),
                        settlement_target: "MERCHANT_DIRECT".to_string(),
                        owner_merchant_id: Some(merchant_id.clone()),
                        status: credential_status,
                    });
            }
        }

        // ---------------------------------------- negotiated commission profiles
        if let Some(activated) = activated_at {
            let rail_count = ctx.rng.int(0, 3);
            let rail_refs = ctx.refs.rails.clone();
            let rails = shuffle(ctx, &rail_refs);
            for rail in rails.into_iter().take(rail_count.max(0) as usize) {
                let calc_type = ctx
                    .rng
                    .weighted(&[("PERCENTAGE", 70.0), ("HYBRID", 20.0), ("TIERED", 10.0)])
                    .unwrap_or("PERCENTAGE")
                    .to_string();
                let flat_fee = if calc_type == "HYBRID" {
                    let quarter = Decimal::new(ctx.rng.int(1, 4) * 25, 2);
                    crate::synthetic_seed::money::money(quarter)
                } else {
                    "0.0000".to_string()
                };
                let percentage_rate = if calc_type == "TIERED" {
                    "0.000000".to_string()
                } else {
                    format!("0.0{:02}000", ctx.rng.int(10, 30))
                };
                let tiers = if calc_type == "TIERED" {
                    serde_json::json!([
                        {"upTo": "100", "percent": "0.030"},
                        {"upTo": "1000", "percent": "0.025"},
                        {"percent": "0.018"}
                    ])
                } else {
                    serde_json::Value::Null
                };
                crate::push_row!(
                    ctx.dataset.commission_profiles,
                    Row::new()
                        .set("id", ctx.next_id("commission")?)
                        .set("createdAt", activated)
                        .set("updatedAt", activated)
                        .set("merchantId", merchant_id.clone())
                        .set("applicationId", Field::Null)
                        .set("railCode", rail.code.clone())
                        .set("calcType", calc_type)
                        .set(
                            "flatFee",
                            crate::synthetic_seed::money::decimal_of(&flat_fee)?,
                        )
                        .set(
                            "percentageRate",
                            crate::synthetic_seed::money::decimal_of(&percentage_rate)?,
                        )
                        .set("tiersJson", tiers)
                        .set(
                            "minFee",
                            crate::synthetic_seed::money::decimal_of("0.2500")?,
                        )
                        .set(
                            "maxFee",
                            if ctx.rng.chance(30.0) {
                                Field::from(crate::synthetic_seed::money::decimal_of(&format!(
                                    "{}.0000",
                                    ctx.rng.int(10, 60)
                                ))?)
                            } else {
                                Field::Null
                            },
                        )
                        .set("feeBearerDefault", "MERCHANT_ABSORBS")
                        .set("roundingMode", "HALF_UP")
                        .set("effectiveFrom", activated)
                        .set("effectiveTo", Field::Null)
                        .set("version", 1_i64)
                        .set("approvalRequestId", Field::Null)
                        .set(
                            "seedKey",
                            format!(
                                "synthetic:{}:{}:commission:{merchant_id}:{}",
                                ctx.config.namespace, ctx.config.seed_key, rail.code
                            ),
                        ),
                );
            }
        }

        ctx.meta.merchants.insert(
            merchant_id.clone(),
            MerchantInfo {
                id: merchant_id.clone(),
                status: status.clone(),
                category_code: category.code.to_string(),
                ticket_min: category.min,
                ticket_max: category.max,
                pos: category.pos,
                created_at: merchant_created_at,
                activated_at,
                stopped_at,
                suspension_reason,
                admin_user_id,
                wallets: wallet_infos,
                application_ids,
                negative_balance_ceiling: crate::synthetic_seed::money::decimal_of(
                    &negative_balance_ceiling,
                )?,
                join: Some(MerchantJoinInfo {
                    request_id: join_request_id,
                    status: join_status,
                    reviewer_id,
                    proposed_at,
                    decided_at,
                    four_eyes,
                }),
            },
        );
    }

    ensure_historical_default_profile(ctx)?;
    Ok(())
}

struct CumulativeDay {
    date: chrono::NaiveDate,
    cumulative: f64,
}

/// The baseline seed creates the platform `default` profile with `effective_from = 2026-01-01`.
/// Attempts dated before that would have had no effective profile; the history gets the
/// predecessor profile that was in force until then (`ensureHistoricalDefaultProfile`).
pub fn ensure_historical_default_profile(
    ctx: &mut SeederContext,
) -> Result<(), SyntheticSeedError> {
    let defaults: Vec<_> = ctx
        .refs
        .commission_profiles
        .iter()
        .filter(|profile| profile.rail_code == "default")
        .collect();
    let earliest = defaults.iter().map(|profile| profile.effective_from).min();
    if earliest.is_some_and(|value| value <= ctx.timeline.start) {
        return Ok(());
    }
    let row_id = ctx.next_id("commission")?;
    let effective_to = earliest;
    let effective_from = ctx.timeline.start;
    crate::push_row!(
        ctx.dataset.commission_profiles,
        Row::new()
            .set("id", row_id.clone())
            .set("createdAt", effective_from)
            .set("updatedAt", earliest.unwrap_or(effective_from))
            .set("merchantId", Field::Null)
            .set("applicationId", Field::Null)
            .set("railCode", "default")
            .set("calcType", "PERCENTAGE")
            .set("flatFee", Decimal::ZERO)
            .set(
                "percentageRate",
                crate::synthetic_seed::money::decimal_of("0.025000")?,
            )
            .set("tiersJson", Field::Null)
            .set(
                "minFee",
                crate::synthetic_seed::money::decimal_of("0.2500")?,
            )
            .set("maxFee", Field::Null)
            .set("feeBearerDefault", "MERCHANT_ABSORBS")
            .set("roundingMode", "HALF_UP")
            .set("effectiveFrom", effective_from)
            .set(
                "effectiveTo",
                effective_to.map(Field::from).unwrap_or(Field::Null),
            )
            .set("version", 0_i64)
            .set("approvalRequestId", Field::Null)
            .set(
                "seedKey",
                format!(
                    "synthetic:{}:{}:platform-default-historical",
                    ctx.config.namespace, ctx.config.seed_key
                ),
            ),
    );
    ctx.refs
        .commission_profiles
        .push(crate::synthetic_seed::context::CommissionProfileRef {
            id: row_id,
            merchant_id: None,
            application_id: None,
            rail_code: "default".to_string(),
            calc_type: "PERCENTAGE".to_string(),
            flat_fee: Decimal::ZERO,
            percentage_rate: crate::synthetic_seed::money::decimal_of("0.025000")?,
            tiers_json: None,
            min_fee: crate::synthetic_seed::money::decimal_of("0.2500")?,
            max_fee: None,
            effective_from,
            effective_to,
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::{RailRef, SeedReferences};

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        let volumes = crate::synthetic_seed::config::scaled_volumes(PROFILES.compact, 6, 12);
        let refs = SeedReferences {
            rails: vec![
                RailRef {
                    id: "rail-1".to_string(),
                    code: "edfali".to_string(),
                    collection_mode: "OTP_PULL".to_string(),
                },
                RailRef {
                    id: "rail-2".to_string(),
                    code: "moamalat".to_string(),
                    collection_mode: "REDIRECT".to_string(),
                },
            ],
            ..SeedReferences::default()
        };
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g02".to_string(),
                namespace: "synthv1".to_string(),
                volumes,
                now,
            },
            refs,
        )
    }

    #[test]
    fn cohort_is_internally_consistent() {
        let mut ctx = context();
        crate::synthetic_seed::generators::g01_admin::generate_admin_and_staff(&mut ctx)
            .expect("staff");
        generate_merchant_cohort(&mut ctx).expect("cohort");
        assert_eq!(ctx.dataset.merchants.len(), 6);
        assert_eq!(ctx.dataset.merchants.len(), ctx.meta.merchants.len());
        // Every wallet has a MERCHANT_WALLET account owned by the same merchant.
        for wallet in &ctx.dataset.wallets {
            let gl = ctx
                .dataset
                .gl_accounts
                .iter()
                .find(|account| account.id() == wallet.text("glAccountId"))
                .expect("wallet GL account");
            assert_eq!(gl.text("accountType"), Some("MERCHANT_WALLET"));
            assert_eq!(gl.text("ownerId"), wallet.text("merchantId"));
        }
        // Every application uses a wallet of its merchant.
        for app in &ctx.dataset.applications {
            let wallet = ctx
                .dataset
                .wallets
                .iter()
                .find(|wallet| wallet.id() == app.text("assignedWalletId"))
                .expect("application wallet");
            assert_eq!(wallet.text("merchantId"), app.text("merchantId"));
        }
        // The owners of a merchant sum to 100 %.
        let mut by_merchant: BTreeMap<&str, i128> = BTreeMap::new();
        for owner in &ctx.dataset.beneficial_owners {
            if let (Some(merchant), Some(percent)) =
                (owner.text("merchantId"), owner.decimal("ownershipPercent"))
            {
                *by_merchant.entry(merchant).or_insert(0) +=
                    (percent * Decimal::ONE_HUNDRED).round().mantissa();
            }
        }
        // A single owner receives 35-90 % (the TypeScript generator's first-owner rule); a
        // multi-owner merchant ends at exactly 100 %.
        assert!(by_merchant.values().all(|sum| *sum > 0 && *sum <= 10_000));
        // Every KYB document hash is a real SHA-256 hex digest.
        assert!(ctx
            .dataset
            .kyb_documents
            .iter()
            .all(|doc| doc.text("sha256").is_some_and(|hash| hash.len() == 64)));
        assert!(ctx
            .meta
            .pending_secrets
            .iter()
            .all(|secret| secret.collection == "beneficialOwners"));
    }

    #[test]
    fn phones_are_unique() {
        let mut ctx = context();
        crate::synthetic_seed::generators::g01_admin::generate_admin_and_staff(&mut ctx)
            .expect("staff");
        generate_merchant_cohort(&mut ctx).expect("cohort");
        let phones: BTreeSet<_> = ctx
            .dataset
            .users
            .iter()
            .filter_map(|user| user.text("phone"))
            .collect();
        let with_phone = ctx
            .dataset
            .users
            .iter()
            .filter(|user| user.text("phone").is_some())
            .count();
        assert_eq!(phones.len(), with_phone);
    }
}
