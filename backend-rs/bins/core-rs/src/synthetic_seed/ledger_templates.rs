//! The engine's journal templates, reproduced line for line.
//!
//! Port of `buildLedgerTemplate` / `buildPaymentConfirmationTemplate` /
//! `refundScenarioFor` from `core-back/engine/ledger/LedgerPoster.ts:338-780`. The TypeScript
//! seeder imports those functions so the synthetic ledger is exactly the ledger a live engine
//! produces. The vocabulary lives in [`crate::synthetic_seed::ledger`] (a local exact copy,
//! because `core-rs` does not depend on `pg-domain-ledger` yet); this module carries the scenario
//! construction and validates it before a row is generated.
//!
//! Every leg is optional through the same rule as the TypeScript `optionalLine`: a zero amount is
//! never booked, because `journal_lines_amount_positive` rejects it.

use rust_decimal::Decimal;

use crate::synthetic_seed::ledger::{AccountType, Direction};

use crate::synthetic_seed::context::OwnershipMode;
use crate::synthetic_seed::error::SyntheticSeedError;

/// The scenarios the seeder needs (the TypeScript `LedgerScenario` subset used by the seeder).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerScenario {
    PlatformHeldConfirmation,
    PlatformHeldFeeAccrual,
    SettlementSweep,
    FeeVarianceTrueUp,
    PayerSurchargeConfirmation,
    SplitSurchargeConfirmation,
    MerchantDirectConfirmation,
    AmlHoldAndRelease,
    Cashout,
    FullRefund,
    ChargebackReserveAndLost,
    AmlVoid,
    ChargebackWon,
    InternalConfirmation,
    InternalRefund,
    SuspenseRefund,
    ChargebackInsufficient,
    SuspenseSettlement,
}

impl LedgerScenario {
    /// The wire name (`LedgerScenario` in TypeScript).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlatformHeldConfirmation => "PLATFORM_HELD_CONFIRMATION",
            Self::PlatformHeldFeeAccrual => "PLATFORM_HELD_FEE_ACCRUAL",
            Self::SettlementSweep => "SETTLEMENT_SWEEP",
            Self::FeeVarianceTrueUp => "FEE_VARIANCE_TRUE_UP",
            Self::PayerSurchargeConfirmation => "PAYER_SURCHARGE_CONFIRMATION",
            Self::SplitSurchargeConfirmation => "SPLIT_SURCHARGE_CONFIRMATION",
            Self::MerchantDirectConfirmation => "MERCHANT_DIRECT_CONFIRMATION",
            Self::AmlHoldAndRelease => "AML_HOLD_AND_RELEASE",
            Self::Cashout => "CASHOUT",
            Self::FullRefund => "FULL_REFUND",
            Self::ChargebackReserveAndLost => "CHARGEBACK_RESERVE_AND_LOST",
            Self::AmlVoid => "AML_VOID",
            Self::ChargebackWon => "CHARGEBACK_WON",
            Self::InternalConfirmation => "INTERNAL_CONFIRMATION",
            Self::InternalRefund => "INTERNAL_REFUND",
            Self::SuspenseRefund => "SUSPENSE_REFUND",
            Self::ChargebackInsufficient => "CHARGEBACK_INSUFFICIENT",
            Self::SuspenseSettlement => "SUSPENSE_SETTLEMENT",
        }
    }
}

/// The scenario stage (`LedgerScenarioStage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerStage {
    Hold,
    Release,
    Confirm,
    Netting,
    Refund,
    Reserve,
    Lost,
}

/// The builder input (`LedgerScenarioInput` + `PaymentConfirmationInput`).
#[derive(Debug, Clone)]
pub struct TemplateInput {
    pub amount: Decimal,
    pub commission_amount: Option<Decimal>,
    pub provider_fee_amount: Option<Decimal>,
    pub gateway_fee_amount: Option<Decimal>,
    pub merchant_amount: Option<Decimal>,
    pub surcharge_amount: Option<Decimal>,
    pub variance_amount: Option<Decimal>,
    pub settled_amount: Option<Decimal>,
    pub stage: Option<LedgerStage>,
    pub ownership_mode: Option<OwnershipMode>,
    pub fee_bearer: Option<String>,
    pub fee_accrual: bool,
}

impl TemplateInput {
    /// The minimal input: a positive amount.
    #[must_use]
    pub fn amount(amount: Decimal) -> Self {
        Self {
            amount,
            commission_amount: None,
            provider_fee_amount: None,
            gateway_fee_amount: None,
            merchant_amount: None,
            surcharge_amount: None,
            variance_amount: None,
            settled_amount: None,
            stage: None,
            ownership_mode: None,
            fee_bearer: None,
            fee_accrual: false,
        }
    }

    #[must_use]
    pub fn with_commission(mut self, value: Decimal) -> Self {
        self.commission_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_gateway_fee(mut self, value: Decimal) -> Self {
        self.gateway_fee_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_provider_fee(mut self, value: Decimal) -> Self {
        self.provider_fee_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_merchant(mut self, value: Decimal) -> Self {
        self.merchant_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_surcharge(mut self, value: Decimal) -> Self {
        self.surcharge_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_settled_amount(mut self, value: Decimal) -> Self {
        self.settled_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_variance_amount(mut self, value: Decimal) -> Self {
        self.variance_amount = Some(value);
        self
    }

    #[must_use]
    pub fn with_stage(mut self, stage: LedgerStage) -> Self {
        self.stage = Some(stage);
        self
    }

    #[must_use]
    pub fn with_ownership(mut self, ownership: OwnershipMode) -> Self {
        self.ownership_mode = Some(ownership);
        self
    }
}

/// One template line before account resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplateLine {
    pub direction: Direction,
    pub amount: Decimal,
    pub account: AccountType,
}

/// A journal template with account *types*; the builders resolve them to ids.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub ref_type: &'static str,
    pub description: &'static str,
    pub lines: Vec<TemplateLine>,
}

fn invalid(message: impl Into<String>) -> SyntheticSeedError {
    SyntheticSeedError::generation(format!("INVALID_LEDGER_AMOUNT: {}", message.into()))
}

fn require_positive(value: Decimal, label: &str) -> Result<Decimal, SyntheticSeedError> {
    if value <= Decimal::ZERO {
        return Err(invalid(format!("{label} must be greater than zero")));
    }
    Ok(value)
}

fn require_non_negative(value: Decimal, label: &str) -> Result<Decimal, SyntheticSeedError> {
    if value < Decimal::ZERO {
        return Err(invalid(format!("{label} must not be negative")));
    }
    Ok(value)
}

/// `buildLedgerTemplate` (`LedgerPoster.ts:338`).
pub fn build_ledger_template(
    scenario: LedgerScenario,
    input: &TemplateInput,
) -> Result<Template, SyntheticSeedError> {
    let amount = require_positive(input.amount, "Transaction amount")?;
    let commission = match input.commission_amount {
        Some(value) => require_non_negative(value, "Commission amount")?,
        None => amount * Decimal::new(3, 2),
    };
    let provider_fee = match input.provider_fee_amount {
        Some(value) => require_non_negative(value, "Provider fee amount")?,
        None => Decimal::ONE,
    };
    let gateway_fee = match input.gateway_fee_amount {
        Some(value) => require_non_negative(value, "Gateway fee amount")?,
        None => Decimal::new(8, 1),
    };
    let merchant_amount = match input.merchant_amount {
        Some(value) => require_non_negative(value, "Merchant amount")?,
        None => amount - commission,
    };

    let mut lines: Vec<TemplateLine> = Vec::new();
    macro_rules! push {
        ($direction:expr, $value:expr, $account:expr $(,)?) => {
            if !$value.is_zero() {
                lines.push(TemplateLine {
                    direction: $direction,
                    amount: $value,
                    account: $account,
                });
            }
        };
    }

    let (ref_type, description) = match scenario {
        LedgerScenario::PlatformHeldConfirmation => {
            let treasury_amount = amount - provider_fee;
            push!(Direction::Debit, treasury_amount, AccountType::Treasury);
            push!(
                Direction::Debit,
                provider_fee,
                AccountType::ProviderFeeExpense,
            );
            push!(
                Direction::Credit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Credit, commission, AccountType::PlatformIncome);
            (
                "PAYMENT_ATTEMPT",
                "Platform-held confirmation with fee deducted at source",
            )
        }
        LedgerScenario::PlatformHeldFeeAccrual => {
            push!(Direction::Debit, amount, AccountType::GatewayClearing);
            push!(
                Direction::Debit,
                gateway_fee,
                AccountType::GatewayFeeExpense
            );
            push!(
                Direction::Credit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Credit, commission, AccountType::PlatformIncome);
            push!(
                Direction::Credit,
                gateway_fee,
                AccountType::GatewayFeeAccrual,
            );
            (
                "PAYMENT_ATTEMPT",
                "Platform-held confirmation with gateway fee accrual",
            )
        }
        LedgerScenario::SettlementSweep => {
            let settled = match input.settled_amount {
                Some(value) => require_positive(value, "Settled amount")?,
                None => amount - gateway_fee,
            };
            push!(Direction::Debit, settled, AccountType::Treasury);
            push!(
                Direction::Debit,
                gateway_fee,
                AccountType::GatewayFeeAccrual,
            );
            push!(Direction::Credit, amount, AccountType::GatewayClearing);
            ("SETTLEMENT_SWEEP", "Gateway settlement sweep")
        }
        LedgerScenario::FeeVarianceTrueUp => {
            let signed = input.variance_amount.unwrap_or(Decimal::new(1, 1));
            let variance = signed.abs();
            if variance.is_zero() {
                ("FEE_VARIANCE", "Gateway settlement fee variance true-up")
            } else if signed.is_sign_negative() {
                push!(Direction::Debit, variance, AccountType::GatewayFeeAccrual);
                push!(Direction::Credit, variance, AccountType::GatewayFeeExpense);
                ("FEE_VARIANCE", "Gateway settlement fee variance true-up")
            } else {
                push!(Direction::Debit, variance, AccountType::GatewayFeeExpense);
                push!(Direction::Credit, variance, AccountType::GatewayFeeAccrual);
                ("FEE_VARIANCE", "Gateway settlement fee variance true-up")
            }
        }
        LedgerScenario::PayerSurchargeConfirmation => {
            let surcharge = match input.surcharge_amount {
                Some(value) => require_non_negative(value, "Payer surcharge amount")?,
                None => commission,
            };
            let charged = amount + surcharge;
            push!(Direction::Debit, charged, AccountType::GatewayClearing);
            push!(
                Direction::Debit,
                gateway_fee,
                AccountType::GatewayFeeExpense
            );
            push!(Direction::Credit, amount, AccountType::MerchantWallet);
            push!(Direction::Credit, commission, AccountType::PlatformIncome);
            push!(
                Direction::Credit,
                gateway_fee,
                AccountType::GatewayFeeAccrual,
            );
            (
                "PAYMENT_ATTEMPT",
                "Payment confirmation with payer surcharge",
            )
        }
        LedgerScenario::SplitSurchargeConfirmation => {
            let surcharge = match input.surcharge_amount {
                Some(value) => require_non_negative(value, "Payer surcharge amount")?,
                None => commission,
            };
            let charged = amount + surcharge;
            push!(Direction::Debit, charged, AccountType::GatewayClearing);
            push!(
                Direction::Debit,
                gateway_fee,
                AccountType::GatewayFeeExpense
            );
            push!(
                Direction::Credit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Credit, commission, AccountType::PlatformIncome);
            push!(
                Direction::Credit,
                gateway_fee,
                AccountType::GatewayFeeAccrual,
            );
            (
                "PAYMENT_ATTEMPT",
                "Payment confirmation with a split fee bearer",
            )
        }
        LedgerScenario::MerchantDirectConfirmation => match input.stage {
            Some(LedgerStage::Refund) => {
                push!(Direction::Debit, commission, AccountType::PlatformIncome);
                push!(
                    Direction::Credit,
                    commission,
                    AccountType::CommissionReceivable,
                );
                (
                    "ADJUSTMENT",
                    "Merchant-direct commission reversal on refund",
                )
            }
            Some(LedgerStage::Netting) => {
                push!(Direction::Debit, commission, AccountType::MerchantWallet);
                push!(
                    Direction::Credit,
                    commission,
                    AccountType::CommissionReceivable,
                );
                ("COMMISSION_NETTING", "Merchant-direct commission netting")
            }
            _ => {
                push!(
                    Direction::Debit,
                    commission,
                    AccountType::CommissionReceivable,
                );
                push!(Direction::Credit, commission, AccountType::PlatformIncome);
                (
                    "PAYMENT_ATTEMPT",
                    "Merchant-owned direct settlement commission recognition",
                )
            }
        },
        LedgerScenario::AmlHoldAndRelease => {
            if input.stage == Some(LedgerStage::Release) {
                push!(Direction::Debit, amount, AccountType::AmlHold);
                push!(
                    Direction::Credit,
                    merchant_amount,
                    AccountType::MerchantWallet,
                );
                push!(Direction::Credit, commission, AccountType::PlatformIncome);
                ("AML_RELEASE", "AML hold checker release")
            } else {
                push!(Direction::Debit, amount, AccountType::GatewayClearing);
                push!(Direction::Credit, amount, AccountType::AmlHold);
                ("PAYMENT_ATTEMPT", "AML threshold hold")
            }
        }
        LedgerScenario::Cashout => {
            push!(Direction::Debit, amount, AccountType::MerchantWallet);
            push!(Direction::Credit, amount, AccountType::Treasury);
            ("ADJUSTMENT", "Merchant cash-out execution")
        }
        LedgerScenario::FullRefund => {
            push!(
                Direction::Debit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Debit, commission, AccountType::PlatformIncome);
            push!(Direction::Credit, amount, AccountType::Treasury);
            ("ADJUSTMENT", "Full refund with commission reversal")
        }
        LedgerScenario::ChargebackReserveAndLost => {
            if input.stage == Some(LedgerStage::Lost) {
                push!(Direction::Debit, amount, AccountType::ChargebackReserve);
                push!(Direction::Credit, amount, AccountType::Treasury);
                ("DISPUTE_OUTCOME", "Chargeback reserve lost")
            } else {
                push!(
                    Direction::Debit,
                    merchant_amount,
                    AccountType::MerchantWallet,
                );
                push!(Direction::Debit, commission, AccountType::PlatformIncome);
                push!(Direction::Credit, amount, AccountType::ChargebackReserve);
                ("DISPUTE_OUTCOME", "Chargeback reserve")
            }
        }
        LedgerScenario::AmlVoid => {
            push!(Direction::Debit, amount, AccountType::AmlHold);
            push!(Direction::Credit, amount, AccountType::Treasury);
            ("AML_VOID", "AML hold void and funds return")
        }
        LedgerScenario::ChargebackWon => {
            push!(Direction::Debit, amount, AccountType::ChargebackReserve);
            push!(
                Direction::Credit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Credit, commission, AccountType::PlatformIncome);
            ("DISPUTE_OUTCOME", "Chargeback won and reserve released")
        }
        LedgerScenario::InternalConfirmation => {
            push!(Direction::Debit, amount, AccountType::Treasury);
            push!(
                Direction::Credit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Credit, commission, AccountType::PlatformIncome);
            (
                "PAYMENT_ATTEMPT",
                "NeomPay internal confirmation under INTERNAL-1",
            )
        }
        LedgerScenario::InternalRefund => {
            push!(
                Direction::Debit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Debit, commission, AccountType::PlatformIncome);
            push!(Direction::Credit, amount, AccountType::Treasury);
            ("ADJUSTMENT", "NeomPay internal refund")
        }
        LedgerScenario::SuspenseRefund => {
            push!(Direction::Debit, amount, AccountType::Suspense);
            push!(Direction::Credit, amount, AccountType::Treasury);
            ("ADJUSTMENT", "Refund of a settlement held in SUSPENSE")
        }
        LedgerScenario::ChargebackInsufficient => {
            push!(
                Direction::Debit,
                merchant_amount,
                AccountType::MerchantWallet,
            );
            push!(Direction::Debit, commission, AccountType::PlatformIncome);
            push!(Direction::Credit, amount, AccountType::ChargebackReserve);
            (
                "DISPUTE_OUTCOME",
                "Chargeback against insufficient merchant wallet",
            )
        }
        LedgerScenario::SuspenseSettlement => {
            let account = if input.ownership_mode == Some(OwnershipMode::Internal) {
                AccountType::Treasury
            } else {
                AccountType::GatewayClearing
            };
            push!(Direction::Debit, amount, account);
            push!(Direction::Credit, amount, AccountType::Suspense);
            (
                "PAYMENT_ATTEMPT",
                "Settlement routed to SUSPENSE because the link slot was already used",
            )
        }
    };

    Ok(Template {
        ref_type,
        description,
        lines,
    })
}

fn require_fee(value: Option<Decimal>, label: &str) -> Result<Decimal, SyntheticSeedError> {
    let Some(value) = value else {
        return Err(SyntheticSeedError::generation(format!(
            "MISSING_FEE_AMOUNT: {label} must be resolved before posting"
        )));
    };
    require_non_negative(value, label)
}

/// `buildPaymentConfirmationTemplate` (`LedgerPoster.ts:702`): strict about every fee the chosen
/// template books.
pub fn build_payment_confirmation_template(
    input: &TemplateInput,
    ownership: OwnershipMode,
    fee_bearer: &str,
    fee_accrual: bool,
) -> Result<Template, SyntheticSeedError> {
    let scenario = match ownership {
        OwnershipMode::Internal => LedgerScenario::InternalConfirmation,
        OwnershipMode::MerchantDirect => LedgerScenario::MerchantDirectConfirmation,
        OwnershipMode::PlatformClearing => {
            if input.commission_amount.is_none() {
                return Err(SyntheticSeedError::generation(
                    "MISSING_COMMISSION_AMOUNT: The platform commission must be resolved from the pinned commission profile",
                ));
            }
            if fee_bearer == "PAYER_SURCHARGE" {
                require_fee(input.gateway_fee_amount, "Gateway fee amount")?;
                require_fee(input.surcharge_amount, "Payer surcharge amount")?;
                LedgerScenario::PayerSurchargeConfirmation
            } else if fee_bearer == "SPLIT" {
                require_fee(input.gateway_fee_amount, "Gateway fee amount")?;
                require_fee(input.surcharge_amount, "Payer surcharge amount")?;
                LedgerScenario::SplitSurchargeConfirmation
            } else if fee_accrual {
                require_fee(input.gateway_fee_amount, "Gateway fee amount")?;
                LedgerScenario::PlatformHeldFeeAccrual
            } else {
                require_fee(input.provider_fee_amount, "Provider fee amount")?;
                LedgerScenario::PlatformHeldConfirmation
            }
        }
    };
    build_ledger_template(scenario, input)
}

/// `refundScenarioFor`: the reversal depends on the ownership mode.
#[must_use]
pub fn refund_scenario_for(
    ownership: OwnershipMode,
) -> (LedgerScenario, Option<LedgerStage>, &'static str) {
    match ownership {
        OwnershipMode::Internal => (LedgerScenario::InternalRefund, None, "INTERNAL_REFUND"),
        OwnershipMode::MerchantDirect => (
            LedgerScenario::MerchantDirectConfirmation,
            Some(LedgerStage::Refund),
            "MERCHANT_DIRECT_REFUND",
        ),
        OwnershipMode::PlatformClearing => (LedgerScenario::FullRefund, None, "FULL_REFUND"),
    }
}

/// The engine's own template validator, over the generated lines.
pub fn validate_template(template: &Template) -> Result<(), SyntheticSeedError> {
    if template.lines.is_empty() {
        return Err(SyntheticSeedError::generation(
            "journal template has no line",
        ));
    }
    let mut debit = Decimal::ZERO;
    let mut credit = Decimal::ZERO;
    for entry in &template.lines {
        if entry.amount <= Decimal::ZERO {
            return Err(SyntheticSeedError::generation(
                "journal template line is not strictly positive",
            ));
        }
        if entry.direction == Direction::Debit {
            debit += entry.amount;
        } else {
            credit += entry.amount;
        }
    }
    if debit != credit {
        return Err(SyntheticSeedError::generation(format!(
            "journal template is unbalanced: debit {debit} != credit {credit}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(value: &str) -> Decimal {
        Decimal::from_str_exact(value).expect("decimal")
    }

    #[test]
    fn platform_held_confirmation_balances() {
        let template = build_ledger_template(
            LedgerScenario::PlatformHeldConfirmation,
            &TemplateInput::amount(dec("100"))
                .with_commission(dec("2.5"))
                .with_merchant(dec("97.5"))
                .with_provider_fee(dec("1")),
        )
        .expect("template");
        validate_template(&template).expect("balanced");
        assert_eq!(template.ref_type, "PAYMENT_ATTEMPT");
        assert_eq!(template.lines.len(), 4);
    }

    #[test]
    fn payer_surcharge_confirmation_balances() {
        let template = build_ledger_template(
            LedgerScenario::PayerSurchargeConfirmation,
            &TemplateInput::amount(dec("100"))
                .with_commission(dec("2.5"))
                .with_surcharge(dec("2.5"))
                .with_gateway_fee(dec("0.8")),
        )
        .expect("template");
        validate_template(&template).expect("balanced");
    }

    #[test]
    fn aml_hold_and_release_balance() {
        let input = TemplateInput::amount(dec("100"))
            .with_commission(dec("2.5"))
            .with_merchant(dec("97.5"));
        let hold = build_ledger_template(LedgerScenario::AmlHoldAndRelease, &input).expect("hold");
        validate_template(&hold).expect("hold balanced");
        let release = build_ledger_template(
            LedgerScenario::AmlHoldAndRelease,
            &input.clone().with_stage(LedgerStage::Release),
        )
        .expect("release");
        validate_template(&release).expect("release balanced");
        assert_eq!(hold.ref_type, "PAYMENT_ATTEMPT");
        assert_eq!(release.ref_type, "AML_RELEASE");
    }

    #[test]
    fn merchant_direct_refund_can_be_empty() {
        let template = build_ledger_template(
            LedgerScenario::MerchantDirectConfirmation,
            &TemplateInput::amount(dec("100"))
                .with_commission(Decimal::ZERO)
                .with_stage(LedgerStage::Refund),
        )
        .expect("template");
        assert!(template.lines.is_empty());
        assert!(validate_template(&template).is_err());
    }

    #[test]
    fn settlement_sweep_balances() {
        let template = build_ledger_template(
            LedgerScenario::SettlementSweep,
            &TemplateInput::amount(dec("100"))
                .with_gateway_fee(dec("0.8"))
                .with_settled_amount(dec("99.2")),
        )
        .expect("template");
        validate_template(&template).expect("balanced");
    }

    #[test]
    fn strict_confirmation_requires_fees_and_commission() {
        let input = TemplateInput::amount(dec("100"));
        assert!(build_payment_confirmation_template(
            &input,
            OwnershipMode::PlatformClearing,
            "MERCHANT_ABSORBS",
            false
        )
        .is_err());
        let with_commission = input.clone().with_commission(dec("1"));
        assert!(build_payment_confirmation_template(
            &with_commission,
            OwnershipMode::PlatformClearing,
            "MERCHANT_ABSORBS",
            false
        )
        .is_err());
        let complete = with_commission
            .with_provider_fee(dec("0.5"))
            .with_merchant(dec("99"));
        assert!(build_payment_confirmation_template(
            &complete,
            OwnershipMode::PlatformClearing,
            "MERCHANT_ABSORBS",
            false
        )
        .is_ok());
    }

    #[test]
    fn refund_scenario_mapping_matches_the_engine() {
        assert_eq!(
            refund_scenario_for(OwnershipMode::PlatformClearing).0,
            LedgerScenario::FullRefund
        );
        assert_eq!(
            refund_scenario_for(OwnershipMode::Internal).0,
            LedgerScenario::InternalRefund
        );
        assert_eq!(
            refund_scenario_for(OwnershipMode::MerchantDirect).1,
            Some(LedgerStage::Refund)
        );
    }
}
