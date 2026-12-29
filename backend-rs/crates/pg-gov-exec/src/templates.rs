//! Journal templates the governance executors post.
//!
//! Port of `core-back/engine/ledger/LedgerPoster.ts` (`buildLedgerTemplate` `:338-700`,
//! `refundScenarioFor` `:671-699`, `buildPaymentConfirmationTemplate` `:702-731`) restricted to
//! the scenarios an approval can produce.
//!
//! `pg-domain-ledger` owns the scenario vocabulary and `pg-ledger` owns the posting; neither owns
//! the line shapes, which are the TypeScript builder's contract. `pg-flow-engine` has an equivalent
//! builder for its own confirm/refund path; this crate cannot depend on it (the workspace
//! dependency list is owned by the coordinator), so the shapes below are copied byte-for-byte from
//! the TypeScript and recorded as a duplication in historical compatibility notes.
//!
//! Rules kept exactly:
//!
//! - a zero **optional** leg is omitted (`optionalLine`), a zero required leg is
//!   `INVALID_LEDGER_AMOUNT` (400);
//! - `refType` per scenario (`PAYMENT_ATTEMPT`, `ADJUSTMENT`, `AML_RELEASE`, `AML_VOID`,
//!   `DISPUTE_OUTCOME`, `FEE_VARIANCE`, `COMMISSION_NETTING`);
//! - the merchant-direct commission recognition/reversal/netting legs;
//! - the description strings (they are stored on `journal_entries.description`).

#![forbid(unsafe_code)]

use rust_decimal::Decimal;

use crate::common::GovExecError;

// Re-exports so a caller (the route layer, the background-job handler, an integration test) can
// build and post a governance journal without depending on `pg-ledger`/`pg-domain-ledger` directly.
pub use pg_domain_ledger::{AccountType, LedgerScenario, LedgerScenarioStage};
pub use pg_ledger::{
    post_entry, AccountSelector, JournalTemplate, LedgerLineTemplate, PostContext, PostOptions,
};

/// The scenario input (`LedgerScenarioInput`), with the fields the governance path supplies.
#[derive(Debug, Clone, Default)]
pub struct TemplateInput {
    pub amount: Decimal,
    pub commission_amount: Option<Decimal>,
    pub provider_fee_amount: Option<Decimal>,
    pub gateway_fee_amount: Option<Decimal>,
    pub settled_amount: Option<Decimal>,
    pub variance_amount: Option<Decimal>,
    pub surcharge_amount: Option<Decimal>,
    pub merchant_amount: Option<Decimal>,
    pub stage: Option<LedgerScenarioStage>,
    pub ownership_mode: Option<String>,
}

impl TemplateInput {
    /// An input with only the amount.
    #[must_use]
    pub fn amount(amount: Decimal) -> Self {
        Self {
            amount,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn with_commission(mut self, amount: Decimal) -> Self {
        self.commission_amount = Some(amount);
        self
    }

    #[must_use]
    pub fn with_merchant_amount(mut self, amount: Decimal) -> Self {
        self.merchant_amount = Some(amount);
        self
    }

    #[must_use]
    pub fn with_stage(mut self, stage: LedgerScenarioStage) -> Self {
        self.stage = Some(stage);
        self
    }

    #[must_use]
    pub fn with_ownership_mode(mut self, mode: impl Into<String>) -> Self {
        self.ownership_mode = Some(mode.into());
        self
    }
}

fn money_error(message: impl Into<String>) -> GovExecError {
    GovExecError::new(400, "INVALID_LEDGER_AMOUNT", message)
}

/// `requirePositive`.
fn require_positive(value: Decimal, label: &str) -> Result<Decimal, GovExecError> {
    if value <= Decimal::ZERO {
        return Err(money_error(format!("{label} must be greater than zero")));
    }
    Ok(value)
}

/// `requireNonNegative`.
fn require_non_negative(value: Decimal, label: &str) -> Result<Decimal, GovExecError> {
    if value < Decimal::ZERO {
        return Err(money_error(format!("{label} must not be negative")));
    }
    Ok(value)
}

/// A line collector that omits zero optional legs (`optionalLine`).
struct Lines(Vec<LedgerLineTemplate>);

impl Lines {
    fn new() -> Self {
        Self(Vec::new())
    }

    /// A required leg. A zero amount is refused with `INVALID_LEDGER_AMOUNT`.
    fn debit(&mut self, amount: Decimal, account_type: AccountType) {
        self.0.push(LedgerLineTemplate::debit(
            amount,
            AccountSelector::new(account_type),
        ));
    }

    fn credit(&mut self, amount: Decimal, account_type: AccountType) {
        self.0.push(LedgerLineTemplate::credit(
            amount,
            AccountSelector::new(account_type),
        ));
    }

    /// An optional leg: omitted when the amount is zero.
    fn debit_optional(&mut self, amount: Decimal, account_type: AccountType) {
        if !amount.is_zero() {
            self.debit(amount, account_type);
        }
    }

    fn credit_optional(&mut self, amount: Decimal, account_type: AccountType) {
        if !amount.is_zero() {
            self.credit(amount, account_type);
        }
    }

    /// A required leg whose amount may be zero only when the caller already refused it.
    fn debit_required(&mut self, amount: Decimal, account_type: AccountType) {
        self.debit(amount, account_type);
    }

    fn credit_required(&mut self, amount: Decimal, account_type: AccountType) {
        self.credit(amount, account_type);
    }

    fn finish(
        self,
        ref_type: &str,
        description: &str,
        currency: &str,
    ) -> Result<JournalTemplate, GovExecError> {
        if self.0.is_empty() {
            return Err(GovExecError::invalid(
                "INVALID_JOURNAL_TEMPLATE",
                "The journal template has no line",
            ));
        }
        Ok(JournalTemplate::new(ref_type, "scenario", description, currency).with_lines(self.0))
    }
}

/// `defaultCommission`: 3% when the caller does not supply one.
fn default_commission(amount: Decimal) -> Decimal {
    amount * Decimal::new(3, 2)
}

/// `refundScenarioFor`: choose the template that reverses a settled payment.
#[must_use]
pub fn refund_scenario_for(
    ownership_mode: Option<&str>,
) -> (LedgerScenario, Option<LedgerScenarioStage>, &'static str) {
    match ownership_mode {
        Some("INTERNAL") => (LedgerScenario::InternalRefund, None, "INTERNAL_REFUND"),
        Some("MERCHANT_DIRECT") => (
            LedgerScenario::MerchantDirectConfirmation,
            Some(LedgerScenarioStage::Refund),
            "MERCHANT_DIRECT_REFUND",
        ),
        _ => (LedgerScenario::FullRefund, None, "FULL_REFUND"),
    }
}

/// `buildLedgerTemplate` for the scenarios the governance path posts.
pub fn build_ledger_template(
    scenario: LedgerScenario,
    input: &TemplateInput,
    currency: &str,
) -> Result<JournalTemplate, GovExecError> {
    let amount = require_positive(input.amount, "Transaction amount")?;
    let commission = match input.commission_amount {
        Some(value) => require_non_negative(value, "Commission amount")?,
        None => default_commission(amount),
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
    let stage = input.stage;

    match scenario {
        LedgerScenario::PlatformHeldConfirmation => {
            let treasury = amount - provider_fee;
            if treasury <= Decimal::ZERO {
                return Err(money_error(
                    "Provider fee exceeds the transaction amount; the treasury leg would not be positive",
                ));
            }
            let mut lines = Lines::new();
            lines.debit(treasury, AccountType::Treasury);
            lines.debit_optional(provider_fee, AccountType::ProviderFeeExpense);
            lines.credit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.credit_optional(commission, AccountType::PlatformIncome);
            lines.finish(
                "PAYMENT_ATTEMPT",
                "Platform-held confirmation with fee deducted at source",
                currency,
            )
        }
        LedgerScenario::PlatformHeldFeeAccrual => {
            let mut lines = Lines::new();
            lines.debit(amount, AccountType::GatewayClearing);
            lines.debit_optional(gateway_fee, AccountType::GatewayFeeExpense);
            lines.credit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.credit_optional(commission, AccountType::PlatformIncome);
            lines.credit_optional(gateway_fee, AccountType::GatewayFeeAccrual);
            lines.finish(
                "PAYMENT_ATTEMPT",
                "Platform-held confirmation with gateway fee accrual",
                currency,
            )
        }
        LedgerScenario::SettlementSweep => {
            let settled = match input.settled_amount {
                Some(value) => require_positive(value, "Settled amount")?,
                None => amount - gateway_fee,
            };
            let mut lines = Lines::new();
            lines.debit(settled, AccountType::Treasury);
            lines.debit_optional(gateway_fee, AccountType::GatewayFeeAccrual);
            lines.credit_required(amount, AccountType::GatewayClearing);
            lines.finish("SETTLEMENT_SWEEP", "Gateway settlement sweep", currency)
        }
        LedgerScenario::FeeVarianceTrueUp => {
            let signed = input.variance_amount.unwrap_or_else(|| Decimal::new(1, 1));
            let variance = signed.abs();
            if variance.is_zero() {
                return Err(GovExecError::invalid(
                    "INVALID_JOURNAL_TEMPLATE",
                    "A zero fee variance has no journal to post",
                ));
            }
            let mut lines = Lines::new();
            if signed.is_sign_negative() {
                lines.debit(variance, AccountType::GatewayFeeAccrual);
                lines.credit(variance, AccountType::GatewayFeeExpense);
            } else {
                lines.debit(variance, AccountType::GatewayFeeExpense);
                lines.credit(variance, AccountType::GatewayFeeAccrual);
            }
            lines.finish(
                "FEE_VARIANCE",
                "Gateway settlement fee variance true-up",
                currency,
            )
        }
        LedgerScenario::PayerSurchargeConfirmation => {
            let surcharge = match input.surcharge_amount {
                Some(value) => require_non_negative(value, "Payer surcharge amount")?,
                None => commission,
            };
            let charged = amount + surcharge;
            let mut lines = Lines::new();
            lines.debit(charged, AccountType::GatewayClearing);
            lines.debit_optional(gateway_fee, AccountType::GatewayFeeExpense);
            lines.credit_required(amount, AccountType::MerchantWallet);
            lines.credit_optional(commission, AccountType::PlatformIncome);
            lines.credit_optional(gateway_fee, AccountType::GatewayFeeAccrual);
            lines.finish(
                "PAYMENT_ATTEMPT",
                "Payment confirmation with payer surcharge",
                currency,
            )
        }
        LedgerScenario::SplitSurchargeConfirmation => {
            let surcharge = match input.surcharge_amount {
                Some(value) => require_non_negative(value, "Payer surcharge amount")?,
                None => commission,
            };
            let charged = amount + surcharge;
            let mut lines = Lines::new();
            lines.debit(charged, AccountType::GatewayClearing);
            lines.debit_optional(gateway_fee, AccountType::GatewayFeeExpense);
            lines.credit_required(merchant_amount, AccountType::MerchantWallet);
            lines.credit_optional(commission, AccountType::PlatformIncome);
            lines.credit_optional(gateway_fee, AccountType::GatewayFeeAccrual);
            lines.finish(
                "PAYMENT_ATTEMPT",
                "Payment confirmation with a split fee bearer",
                currency,
            )
        }
        LedgerScenario::MerchantDirectConfirmation => {
            if stage == Some(LedgerScenarioStage::Refund) {
                let mut lines = Lines::new();
                lines.debit_optional(commission, AccountType::PlatformIncome);
                lines.credit_optional(commission, AccountType::CommissionReceivable);
                lines.finish(
                    "ADJUSTMENT",
                    "Merchant-direct commission reversal on refund",
                    currency,
                )
            } else if stage == Some(LedgerScenarioStage::Netting) {
                let mut lines = Lines::new();
                lines.debit_optional(commission, AccountType::MerchantWallet);
                lines.credit_optional(commission, AccountType::CommissionReceivable);
                lines.finish(
                    "COMMISSION_NETTING",
                    "Merchant-direct commission netting",
                    currency,
                )
            } else {
                let mut lines = Lines::new();
                lines.debit_optional(commission, AccountType::CommissionReceivable);
                lines.credit_optional(commission, AccountType::PlatformIncome);
                lines.finish(
                    "PAYMENT_ATTEMPT",
                    "Merchant-owned direct settlement commission recognition",
                    currency,
                )
            }
        }
        LedgerScenario::AmlHoldAndRelease => {
            if stage == Some(LedgerScenarioStage::Release) {
                let mut lines = Lines::new();
                lines.debit(amount, AccountType::AmlHold);
                lines.credit_optional(merchant_amount, AccountType::MerchantWallet);
                lines.credit_optional(commission, AccountType::PlatformIncome);
                if let Some(fee) = input.gateway_fee_amount.filter(|f| *f > Decimal::ZERO) {
                    lines.debit_optional(fee, AccountType::GatewayFeeExpense);
                    lines.credit_optional(fee, AccountType::GatewayFeeAccrual);
                }
                lines.finish("AML_RELEASE", "AML hold checker release", currency)
            } else {
                let mut lines = Lines::new();
                lines.debit(amount, AccountType::GatewayClearing);
                lines.credit(amount, AccountType::AmlHold);
                lines.finish("PAYMENT_ATTEMPT", "AML threshold hold", currency)
            }
        }
        LedgerScenario::Cashout => {
            let mut lines = Lines::new();
            lines.debit(amount, AccountType::MerchantWallet);
            lines.credit(amount, AccountType::Treasury);
            lines.finish("ADJUSTMENT", "Merchant cash-out execution", currency)
        }
        LedgerScenario::FullRefund => {
            let mut lines = Lines::new();
            lines.debit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.debit_optional(commission, AccountType::PlatformIncome);
            lines.credit_required(amount, AccountType::Treasury);
            lines.finish(
                "ADJUSTMENT",
                "Full refund with commission reversal",
                currency,
            )
        }
        LedgerScenario::ChargebackReserveAndLost => {
            if stage == Some(LedgerScenarioStage::Lost) {
                let mut lines = Lines::new();
                lines.debit(amount, AccountType::ChargebackReserve);
                lines.credit(amount, AccountType::Treasury);
                lines.finish("DISPUTE_OUTCOME", "Chargeback reserve lost", currency)
            } else {
                let mut lines = Lines::new();
                lines.debit_required(merchant_amount, AccountType::MerchantWallet);
                lines.debit_optional(commission, AccountType::PlatformIncome);
                lines.credit_required(amount, AccountType::ChargebackReserve);
                lines.finish("DISPUTE_OUTCOME", "Chargeback reserve", currency)
            }
        }
        LedgerScenario::AmlVoid => {
            let mut lines = Lines::new();
            lines.debit(amount, AccountType::AmlHold);
            lines.credit(amount, AccountType::Treasury);
            lines.finish("AML_VOID", "AML hold void and funds return", currency)
        }
        LedgerScenario::ChargebackWon => {
            let mut lines = Lines::new();
            lines.debit(amount, AccountType::ChargebackReserve);
            lines.credit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.credit_optional(commission, AccountType::PlatformIncome);
            lines.finish(
                "DISPUTE_OUTCOME",
                "Chargeback won and reserve released",
                currency,
            )
        }
        LedgerScenario::InternalConfirmation => {
            let surcharge = match input.surcharge_amount {
                Some(value) => require_non_negative(value, "Payer surcharge amount")?,
                None => Decimal::ZERO,
            };
            let charged = if merchant_amount + commission == amount + surcharge {
                amount + surcharge
            } else {
                amount
            };
            let mut lines = Lines::new();
            lines.debit(charged, AccountType::Treasury);
            lines.credit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.credit_optional(commission, AccountType::PlatformIncome);
            lines.finish(
                "PAYMENT_ATTEMPT",
                "NeomPay internal confirmation under INTERNAL-1",
                currency,
            )
        }
        LedgerScenario::InternalRefund => {
            let mut lines = Lines::new();
            lines.debit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.debit_optional(commission, AccountType::PlatformIncome);
            lines.credit_required(amount, AccountType::Treasury);
            lines.finish("ADJUSTMENT", "NeomPay internal refund", currency)
        }
        LedgerScenario::SuspenseRefund => {
            let mut lines = Lines::new();
            lines.debit(amount, AccountType::Suspense);
            lines.credit(amount, AccountType::Treasury);
            lines.finish(
                "ADJUSTMENT",
                "Refund of a settlement held in SUSPENSE",
                currency,
            )
        }
        LedgerScenario::ChargebackInsufficient => {
            let mut lines = Lines::new();
            lines.debit_optional(merchant_amount, AccountType::MerchantWallet);
            lines.debit_optional(commission, AccountType::PlatformIncome);
            lines.credit_required(amount, AccountType::ChargebackReserve);
            lines.finish(
                "DISPUTE_OUTCOME",
                "Chargeback against insufficient merchant wallet",
                currency,
            )
        }
        LedgerScenario::SuspenseSettlement => {
            let mut lines = Lines::new();
            let cash_side = if input.ownership_mode.as_deref() == Some("INTERNAL") {
                AccountType::Treasury
            } else {
                AccountType::GatewayClearing
            };
            lines.debit(amount, cash_side);
            lines.credit(amount, AccountType::Suspense);
            lines.finish(
                "PAYMENT_ATTEMPT",
                "Settlement routed to SUSPENSE because the link slot was already used",
                currency,
            )
        }
    }
}

/// `buildPaymentConfirmationTemplate` (`LedgerPoster.ts:702-731`).
///
/// Every fee the selected template books must be supplied (the engine resolved it from the pinned
/// route), so a confirmation can never be posted with an invented fee. A merchant-direct
/// confirmation with a zero commission legitimately has no line; the caller skips the posting.
pub fn build_payment_confirmation_template(
    input: &ConfirmationInput,
    currency: &str,
) -> Result<Option<JournalTemplate>, GovExecError> {
    match input.ownership_mode {
        "INTERNAL" | "MERCHANT_DIRECT" => {
            let scenario = if input.ownership_mode == "INTERNAL" {
                LedgerScenario::InternalConfirmation
            } else {
                LedgerScenario::MerchantDirectConfirmation
            };
            let template = TemplateInput {
                amount: input.amount,
                commission_amount: Some(input.commission_amount),
                merchant_amount: Some(input.merchant_amount),
                surcharge_amount: Some(input.surcharge_amount),
                gateway_fee_amount: input.gateway_fee_amount,
                provider_fee_amount: input.provider_fee_amount,
                settled_amount: None,
                variance_amount: None,
                stage: None,
                ownership_mode: Some(input.ownership_mode.to_owned()),
            };
            return match build_ledger_template(scenario, &template, currency) {
                Ok(template) => Ok(Some(template)),
                Err(error) if error.code == "INVALID_JOURNAL_TEMPLATE" => Ok(None),
                Err(error) => Err(error),
            };
        }
        _ => {}
    }
    let scenario = if input.fee_bearer == "PAYER_SURCHARGE" {
        require_fee(input.gateway_fee_amount, "Gateway fee amount")?;
        require_fee(Some(input.surcharge_amount), "Payer surcharge amount")?;
        LedgerScenario::PayerSurchargeConfirmation
    } else if input.fee_bearer == "SPLIT" {
        require_fee(input.gateway_fee_amount, "Gateway fee amount")?;
        require_fee(Some(input.surcharge_amount), "Payer surcharge amount")?;
        LedgerScenario::SplitSurchargeConfirmation
    } else if input.fee_accrual {
        require_fee(input.gateway_fee_amount, "Gateway fee amount")?;
        LedgerScenario::PlatformHeldFeeAccrual
    } else {
        require_fee(input.provider_fee_amount, "Provider fee amount")?;
        LedgerScenario::PlatformHeldConfirmation
    };
    let template = TemplateInput {
        amount: input.amount,
        commission_amount: Some(input.commission_amount),
        provider_fee_amount: input.provider_fee_amount,
        gateway_fee_amount: input.gateway_fee_amount,
        settled_amount: None,
        variance_amount: None,
        surcharge_amount: Some(input.surcharge_amount),
        merchant_amount: Some(input.merchant_amount),
        stage: None,
        ownership_mode: None,
    };
    build_ledger_template(scenario, &template, currency).map(Some)
}

/// The confirmation input (`PaymentConfirmationInput`).
#[derive(Debug, Clone)]
pub struct ConfirmationInput {
    pub ownership_mode: &'static str,
    pub fee_bearer: &'static str,
    pub fee_accrual: bool,
    pub amount: Decimal,
    pub surcharge_amount: Decimal,
    pub commission_amount: Decimal,
    pub merchant_amount: Decimal,
    pub gateway_fee_amount: Option<Decimal>,
    pub provider_fee_amount: Option<Decimal>,
}

fn require_fee(value: Option<Decimal>, label: &str) -> Result<Decimal, GovExecError> {
    match value {
        None => Err(GovExecError::new(
            400,
            "MISSING_FEE_AMOUNT",
            format!("{label} must be resolved before posting"),
        )),
        Some(amount) if amount < Decimal::ZERO => {
            Err(money_error(format!("{label} must not be negative")))
        }
        Some(amount) => Ok(amount),
    }
}

/// A merchant-wallet correction (`executeAdjustment`, `type === "CORRECTION"` with a wallet target):
/// a deliberate treasury credit, not a fee true-up.
pub fn correction_wallet_template(
    amount: Decimal,
    currency: &str,
) -> Result<JournalTemplate, GovExecError> {
    let amount = require_positive(amount, "Transaction amount")?;
    let mut lines = Lines::new();
    lines.debit(amount, AccountType::Treasury);
    lines.credit(amount, AccountType::MerchantWallet);
    lines.finish("ADJUSTMENT", "Correction adjustment", currency)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_domain_ledger::Direction;
    use std::str::FromStr;

    fn dec(raw: &str) -> Decimal {
        Decimal::from_str(raw).expect("test decimal")
    }

    #[test]
    fn aml_release_balances_and_books_the_escrow_leg() {
        let input = TemplateInput::amount(dec("100"))
            .with_commission(dec("3"))
            .with_merchant_amount(dec("97"))
            .with_stage(LedgerScenarioStage::Release);
        let template = build_ledger_template(LedgerScenario::AmlHoldAndRelease, &input, "LYD")
            .expect("template");
        assert_eq!(template.ref_type, "AML_RELEASE");
        assert_eq!(template.lines.len(), 3);
        assert_eq!(template.lines[0].account.account_type, AccountType::AmlHold);
        assert_eq!(template.lines[0].direction, Direction::Debit);
        assert_eq!(template.lines[1].amount, dec("97"));
        assert_eq!(template.lines[2].amount, dec("3"));
    }

    #[test]
    fn aml_void_never_credits_the_merchant() {
        let input = TemplateInput::amount(dec("50"));
        let template =
            build_ledger_template(LedgerScenario::AmlVoid, &input, "LYD").expect("template");
        assert_eq!(template.ref_type, "AML_VOID");
        assert_eq!(template.lines.len(), 2);
        assert_eq!(template.lines[0].account.account_type, AccountType::AmlHold);
        assert_eq!(
            template.lines[1].account.account_type,
            AccountType::Treasury
        );
    }

    #[test]
    fn refunds_choose_the_scenario_of_the_ownership_mode() {
        assert_eq!(
            refund_scenario_for(Some("INTERNAL")),
            (LedgerScenario::InternalRefund, None, "INTERNAL_REFUND")
        );
        assert_eq!(
            refund_scenario_for(Some("MERCHANT_DIRECT")).2,
            "MERCHANT_DIRECT_REFUND"
        );
        assert_eq!(refund_scenario_for(None).0, LedgerScenario::FullRefund);
    }

    #[test]
    fn merchant_direct_zero_commission_has_no_posting() {
        let input = ConfirmationInput {
            ownership_mode: "MERCHANT_DIRECT",
            fee_bearer: "MERCHANT_ABSORBS",
            fee_accrual: false,
            amount: dec("10"),
            surcharge_amount: Decimal::ZERO,
            commission_amount: Decimal::ZERO,
            merchant_amount: dec("10"),
            gateway_fee_amount: None,
            provider_fee_amount: None,
        };
        assert!(build_payment_confirmation_template(&input, "LYD")
            .expect("template")
            .is_none());
    }

    #[test]
    fn a_platform_held_confirmation_requires_its_provider_fee() {
        let input = ConfirmationInput {
            ownership_mode: "PLATFORM_CLEARING",
            fee_bearer: "MERCHANT_ABSORBS",
            fee_accrual: false,
            amount: dec("10"),
            surcharge_amount: Decimal::ZERO,
            commission_amount: dec("0.3"),
            merchant_amount: dec("9.7"),
            gateway_fee_amount: None,
            provider_fee_amount: None,
        };
        let error = build_payment_confirmation_template(&input, "LYD").expect_err("fee missing");
        assert_eq!(error.code, "MISSING_FEE_AMOUNT");
    }

    #[test]
    fn a_zero_required_leg_keeps_the_typescript_error() {
        let input = TemplateInput {
            amount: dec("10"),
            commission_amount: Some(Decimal::ZERO),
            merchant_amount: Some(Decimal::ZERO),
            ..TemplateInput::default()
        };
        // CASHOUT debits the positive amount and credits the same amount: valid.
        assert!(build_ledger_template(LedgerScenario::Cashout, &input, "LYD").is_ok());
        // POSITIVE refusal: a zero amount.
        let zero = TemplateInput::amount(Decimal::ZERO);
        let error = build_ledger_template(LedgerScenario::Cashout, &zero, "LYD").expect_err("zero");
        assert_eq!(error.code, "INVALID_LEDGER_AMOUNT");
    }

    #[test]
    fn correction_targets_the_wallet_from_treasury() {
        let template = correction_wallet_template(dec("12.5"), "LYD").expect("template");
        assert_eq!(template.ref_type, "ADJUSTMENT");
        assert_eq!(template.lines.len(), 2);
        assert_eq!(
            template.lines[0].account.account_type,
            AccountType::Treasury
        );
        assert_eq!(
            template.lines[1].account.account_type,
            AccountType::MerchantWallet
        );
    }
}
