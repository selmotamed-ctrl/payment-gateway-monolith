//! Local ledger vocabulary and shard routing.
//!
//! `core-rs` does not currently depend on `pg-domain-ledger`/`pg-ledger` (the coordinator owns
//! `Cargo.toml`; this agent cannot add the dependency). The seeder therefore carries an exact,
//! small copy of the parts the TypeScript seeder imports:
//!
//! | This module | TypeScript | Rust crate (when wired) |
//! | :--- | :--- | :--- |
//! | [`AccountType`], [`Direction`] | `LedgerPoster.ts:6-20` | `pg_domain_ledger::template` |
//! | [`initial_shard_width`] | `shardRouting.ts:52-63` | `pg_domain_ledger::shard::initial_shard_width` |
//! | [`route_line`] | `shardRouting.ts:70-82` | `pg_domain_ledger::shard::route_line` |
//! | [`fnv1a32_utf16`] | `shardBalances.ts:11-18` | `pg_domain_ledger::shard::fnv1a32_utf16` |
//!
//! The copy is unit-tested against the constants and the wallet rule. When the coordinator adds
//! `pg-domain-ledger.workspace = true` to `bins/core-rs/Cargo.toml`, replace these imports and
//! delete this module (recorded as a deviation candidate: no dependency was available at authoring
//! time).

/// The direction of a journal line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Debit,
    Credit,
}

impl Direction {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debit => "DEBIT",
            Self::Credit => "CREDIT",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "DEBIT" => Some(Self::Debit),
            "CREDIT" => Some(Self::Credit),
            _ => None,
        }
    }
}

/// The chart of accounts (`LedgerAccountType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccountType {
    Treasury,
    GatewayClearing,
    MerchantWallet,
    PlatformIncome,
    ProviderFeeExpense,
    GatewayFeeExpense,
    GatewayFeeAccrual,
    CommissionReceivable,
    AmlHold,
    ChargebackReserve,
    Suspense,
}

impl AccountType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Treasury => "TREASURY",
            Self::GatewayClearing => "GATEWAY_CLEARING",
            Self::MerchantWallet => "MERCHANT_WALLET",
            Self::PlatformIncome => "PLATFORM_INCOME",
            Self::ProviderFeeExpense => "PROVIDER_FEE_EXPENSE",
            Self::GatewayFeeExpense => "GATEWAY_FEE_EXPENSE",
            Self::GatewayFeeAccrual => "GATEWAY_FEE_ACCRUAL",
            Self::CommissionReceivable => "COMMISSION_RECEIVABLE",
            Self::AmlHold => "AML_HOLD",
            Self::ChargebackReserve => "CHARGEBACK_RESERVE",
            Self::Suspense => "SUSPENSE",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "TREASURY" => Some(Self::Treasury),
            "GATEWAY_CLEARING" => Some(Self::GatewayClearing),
            "MERCHANT_WALLET" => Some(Self::MerchantWallet),
            "PLATFORM_INCOME" => Some(Self::PlatformIncome),
            "PROVIDER_FEE_EXPENSE" => Some(Self::ProviderFeeExpense),
            "GATEWAY_FEE_EXPENSE" => Some(Self::GatewayFeeExpense),
            "GATEWAY_FEE_ACCRUAL" => Some(Self::GatewayFeeAccrual),
            "COMMISSION_RECEIVABLE" => Some(Self::CommissionReceivable),
            "AML_HOLD" => Some(Self::AmlHold),
            "CHARGEBACK_RESERVE" => Some(Self::ChargebackReserve),
            "SUSPENSE" => Some(Self::Suspense),
            _ => None,
        }
    }

    /// `DEBIT_NATURAL_ACCOUNT_TYPES` (`shardRouting.ts:38-45`).
    #[must_use]
    pub fn is_debit_natural(self) -> bool {
        matches!(
            self,
            Self::Treasury
                | Self::GatewayClearing
                | Self::CommissionReceivable
                | Self::ProviderFeeExpense
                | Self::GatewayFeeExpense
        )
    }

    /// `BALANCE_GUARDED_ACCOUNT_TYPES`: only the merchant wallet.
    #[must_use]
    pub fn is_balance_guarded(self) -> bool {
        matches!(self, Self::MerchantWallet)
    }

    /// `ACCOUNT_SCOPING = MERCHANT`.
    #[must_use]
    pub fn is_merchant_scoped(self) -> bool {
        matches!(self, Self::MerchantWallet)
    }

    /// `ACCOUNT_SCOPING = GATEWAY`.
    #[must_use]
    pub fn is_gateway_scoped(self) -> bool {
        matches!(self, Self::GatewayClearing)
    }
}

/// Smallest legal width.
pub const MIN_SHARD_WIDTH: u32 = 1;
/// Largest legal width.
pub const MAX_SHARD_WIDTH: u32 = 256;
/// New non-hot system account width (`shardRouting.ts:20`).
pub const INITIAL_SYSTEM_SHARD_WIDTH: u32 = 16;
/// Interim hot-account width (TREASURY, GATEWAY_CLEARING, PLATFORM_INCOME).
pub const HOT_SYSTEM_SHARD_WIDTH: u32 = 128;

/// FNV-1a 32-bit over UTF-16 code units, exactly like JavaScript's `charCodeAt` loop.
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

/// Clamps a width into `1..=256`.
#[must_use]
pub fn clamp_shard_width(width: u32) -> u32 {
    width.clamp(MIN_SHARD_WIDTH, MAX_SHARD_WIDTH)
}

/// The routing width a new account starts with (`initialShardWidth`).
#[must_use]
pub fn initial_shard_width(account_type: AccountType) -> u32 {
    if account_type.is_balance_guarded() {
        return 64;
    }
    if matches!(
        account_type,
        AccountType::Treasury | AccountType::GatewayClearing | AccountType::PlatformIncome
    ) {
        HOT_SYSTEM_SHARD_WIDTH
    } else {
        INITIAL_SYSTEM_SHARD_WIDTH
    }
}

/// `reducesBalance`: true when a line lowers the account's natural balance.
#[must_use]
pub fn reduces_balance(account_type: AccountType, direction: Direction) -> bool {
    if account_type.is_debit_natural() {
        matches!(direction, Direction::Credit)
    } else {
        matches!(direction, Direction::Debit)
    }
}

/// `routeLine`: wallet balance-reducing lines go to shard 0; otherwise `fnv1a(refId) % width`.
#[must_use]
pub fn route_line(
    account_type: AccountType,
    width: u32,
    ref_id: &str,
    direction: Direction,
) -> u32 {
    let effective = clamp_shard_width(width);
    if effective == MIN_SHARD_WIDTH {
        return 0;
    }
    if account_type.is_balance_guarded() && reduces_balance(account_type, direction) {
        return 0;
    }
    fnv1a32_utf16(ref_id) % effective
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_type_round_trips() {
        for account_type in [
            AccountType::Treasury,
            AccountType::GatewayClearing,
            AccountType::MerchantWallet,
            AccountType::PlatformIncome,
            AccountType::ProviderFeeExpense,
            AccountType::GatewayFeeExpense,
            AccountType::GatewayFeeAccrual,
            AccountType::CommissionReceivable,
            AccountType::AmlHold,
            AccountType::ChargebackReserve,
            AccountType::Suspense,
        ] {
            assert_eq!(
                AccountType::parse(account_type.as_str()),
                Some(account_type)
            );
        }
        assert_eq!(AccountType::parse("NOPE"), None);
        assert_eq!(Direction::parse("debit"), Some(Direction::Debit));
        assert_eq!(Direction::parse("x"), None);
    }

    #[test]
    fn fnv_matches_the_reference_vectors() {
        // FNV-1a 32-bit over ASCII is the same with UTF-8 and UTF-16 code units.
        assert_eq!(fnv1a32_utf16(""), 0x811c_9dc5);
        assert_eq!(fnv1a32_utf16("a"), 0xe40c_292c);
        assert_eq!(fnv1a32_utf16("foobar"), 0xbf9c_f968);
    }

    #[test]
    fn widths_and_wallet_rule() {
        assert_eq!(initial_shard_width(AccountType::MerchantWallet), 64);
        assert_eq!(initial_shard_width(AccountType::Treasury), 128);
        assert_eq!(initial_shard_width(AccountType::AmlHold), 16);
        for width in [1_u32, 16, 128, 256] {
            let shard = route_line(AccountType::Treasury, width, "ref-1", Direction::Debit);
            assert!(shard < width.max(1));
        }
        for _ in 0..100 {
            assert_eq!(
                route_line(
                    AccountType::MerchantWallet,
                    16,
                    "any-reference",
                    Direction::Debit
                ),
                0,
                "a wallet debit must always land on shard 0"
            );
        }
    }
}
