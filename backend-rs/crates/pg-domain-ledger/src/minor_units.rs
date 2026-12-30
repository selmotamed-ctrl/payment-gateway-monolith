//! Overflow-checked fixed-point money at the database's exact `NUMERIC(18,4)` scale.
//!
//! PostgreSQL stores ledger money as `NUMERIC(18,4)`: up to 14 integer digits and 4 fractional
//! digits (`±99_999_999_999_999.9999`). Every value in that domain fits exactly in an `i64`
//! scaled by `10_000` (`±999_999_999_999_999_999`, well inside `i64::MAX ≈ 9.22e18`).
//!
//! This module is strictly opt-in for hot-path arithmetic and formatting; callers that see values
//! outside `NUMERIC(18,4)` or with `scale > 4` fall back explicitly to [`rust_decimal::Decimal`]
//! so no precision is ever lost and no floating point ever appears.

#![forbid(unsafe_code)]

use rust_decimal::{Decimal, RoundingStrategy};

/// Number of fractional digits in `NUMERIC(18,4)`.
pub const MONEY_SCALE_4: u32 = 4;

/// Scaling factor `10^4` for [`MinorUnits4`].
pub const SCALE_FACTOR_4: i64 = 10_000;

/// Largest value representable in `NUMERIC(18,4)`: `99_999_999_999_999.9999`.
pub const MAX_MINOR_UNITS_4: i64 = 999_999_999_999_999_999;

/// Smallest value representable in `NUMERIC(18,4)`: `-99_999_999_999_999.9999`.
pub const MIN_MINOR_UNITS_4: i64 = -MAX_MINOR_UNITS_4;

const POW10: [i128; 5] = [1, 10, 100, 1_000, 10_000];

/// Exact signed fixed-point money in `10^-4` units within `NUMERIC(18,4)`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MinorUnits4(i64);

impl MinorUnits4 {
    /// Zero (`0.0000`).
    pub const ZERO: Self = Self(0);

    /// Constructs a [`MinorUnits4`] if `units` is inside `NUMERIC(18,4)` bounds.
    #[must_use]
    pub const fn new(units: i64) -> Option<Self> {
        if units >= MIN_MINOR_UNITS_4 && units <= MAX_MINOR_UNITS_4 {
            Some(Self(units))
        } else {
            None
        }
    }

    /// Raw scaled integer (`value * 10_000`).
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// Checked addition staying strictly within `NUMERIC(18,4)` bounds.
    #[must_use]
    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        match self.0.checked_add(rhs.0) {
            Some(sum) => Self::new(sum),
            None => None,
        }
    }

    /// Checked subtraction staying strictly within `NUMERIC(18,4)` bounds.
    #[must_use]
    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        match self.0.checked_sub(rhs.0) {
            Some(diff) => Self::new(diff),
            None => None,
        }
    }

    /// Checked negation (always succeeds for in-range values because bounds are symmetric).
    #[must_use]
    pub const fn checked_neg(self) -> Option<Self> {
        match self.0.checked_neg() {
            Some(neg) => Self::new(neg),
            None => None,
        }
    }

    /// Exact conversion from [`Decimal`] without rounding or truncation.
    ///
    /// Returns `None` if `value.scale() > 4` or if the scaled value lies outside `NUMERIC(18,4)`.
    #[must_use]
    #[inline]
    pub fn try_from_decimal(value: Decimal) -> Option<Self> {
        let scale = value.scale();
        if scale > MONEY_SCALE_4 {
            return None;
        }
        let mantissa = value.mantissa();
        let scaled = if scale == MONEY_SCALE_4 {
            mantissa
        } else {
            mantissa.checked_mul(POW10[(MONEY_SCALE_4 - scale) as usize])?
        };
        if scaled >= i128::from(MIN_MINOR_UNITS_4) && scaled <= i128::from(MAX_MINOR_UNITS_4) {
            Some(Self(scaled as i64))
        } else {
            None
        }
    }

    /// Converts from [`Decimal`], rounding half-up (`MidpointAwayFromZero`) **only** when
    /// `value.scale() > 4`. Returns `None` if the rounded value lies outside `NUMERIC(18,4)`.
    #[must_use]
    #[inline]
    pub fn try_from_decimal_round_half_up(value: Decimal) -> Option<Self> {
        let rounded = if value.scale() > MONEY_SCALE_4 {
            value.round_dp_with_strategy(MONEY_SCALE_4, RoundingStrategy::MidpointAwayFromZero)
        } else {
            value
        };
        Self::try_from_decimal(rounded)
    }

    /// Exact conversion back to [`Decimal`] with scale `4`.
    #[must_use]
    #[inline]
    pub fn to_decimal(self) -> Decimal {
        Decimal::new(self.0, MONEY_SCALE_4)
    }

    /// Writes the canonical fixed-4 ASCII decimal representation (e.g. `"10.0000"`, `"-0.0001"`,
    /// normalising `-0` to `"0.0000"`) into the tail of `buf` and returns the starting index.
    ///
    /// Maximum output length is 20 bytes (`"-99999999999999.9999"`), so a 24-byte stack buffer
    /// never overflows or allocates.
    #[must_use]
    #[inline]
    pub fn write_fixed_4_ascii(self, buf: &mut [u8; 24]) -> usize {
        if self.0 == 0 {
            let zero = b"0.0000";
            let start = buf.len() - zero.len();
            buf[start..].copy_from_slice(zero);
            return start;
        }
        let negative = self.0 < 0;
        let abs = self.0.unsigned_abs();
        let mut int_part = abs / 10_000;
        let frac_part = abs % 10_000;

        let mut cursor = buf.len();
        let mut f = frac_part;
        for _ in 0..4 {
            cursor -= 1;
            buf[cursor] = b'0' + (f % 10) as u8;
            f /= 10;
        }
        cursor -= 1;
        buf[cursor] = b'.';
        if int_part == 0 {
            cursor -= 1;
            buf[cursor] = b'0';
        } else {
            while int_part > 0 {
                cursor -= 1;
                buf[cursor] = b'0' + (int_part % 10) as u8;
                int_part /= 10;
            }
        }
        if negative {
            cursor -= 1;
            buf[cursor] = b'-';
        }
        cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn round_trips_numeric_18_4_bounds_exactly() {
        for raw in [
            "0",
            "-0",
            "0.0000",
            "0.0001",
            "-0.0001",
            "10",
            "10.5",
            "10.25",
            "10.125",
            "10.1234",
            "99999999999999.9999",
            "-99999999999999.9999",
        ] {
            let d = Decimal::from_str(raw).expect("valid decimal");
            let m = MinorUnits4::try_from_decimal(d).expect("fits NUMERIC(18,4)");
            assert_eq!(m.to_decimal(), d);

            let mut buf = [0u8; 24];
            let start = m.write_fixed_4_ascii(&mut buf);
            let formatted = std::str::from_utf8(&buf[start..]).expect("ascii");
            let expected_dec = if d.is_zero() { Decimal::ZERO } else { d };
            assert_eq!(formatted, format!("{expected_dec:.4}"));
        }
    }

    #[test]
    fn rejects_scale_gt_4_without_rounding_and_out_of_range_values() {
        assert!(MinorUnits4::try_from_decimal(Decimal::from_str("1.00005").unwrap()).is_none());
        assert!(
            MinorUnits4::try_from_decimal(Decimal::from_str("100000000000000.0000").unwrap())
                .is_none()
        );
        assert!(
            MinorUnits4::try_from_decimal(Decimal::from_str("-100000000000000.0000").unwrap())
                .is_none()
        );
        assert!(MinorUnits4::new(MAX_MINOR_UNITS_4 + 1).is_none());
        assert!(MinorUnits4::new(MIN_MINOR_UNITS_4 - 1).is_none());
        assert!(MinorUnits4::new(MAX_MINOR_UNITS_4)
            .unwrap()
            .checked_add(MinorUnits4::new(1).unwrap())
            .is_none());
        assert!(MinorUnits4::new(MIN_MINOR_UNITS_4)
            .unwrap()
            .checked_sub(MinorUnits4::new(1).unwrap())
            .is_none());
    }

    #[test]
    fn round_half_up_matches_rust_decimal_differential_oracle() {
        let mut seed: u64 = 0x517c_c1b7_2722_0a95;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        for _ in 0..10_000 {
            let scale = (next() % 8) as u32;
            let raw_mag = (next() % 1_000_000_000_000) as i64;
            let signed = if next() & 1 == 0 { raw_mag } else { -raw_mag };
            let dec = Decimal::new(signed, scale);
            let oracle = dec.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero);
            let expected = MinorUnits4::try_from_decimal(oracle);
            let actual = MinorUnits4::try_from_decimal_round_half_up(dec);
            assert_eq!(actual, expected, "mismatch for dec={dec} (scale={scale})");
            if let Some(m) = actual {
                let mut buf = [0u8; 24];
                let start = m.write_fixed_4_ascii(&mut buf);
                let expected_dec = if oracle.is_zero() {
                    Decimal::ZERO
                } else {
                    oracle
                };
                assert_eq!(
                    std::str::from_utf8(&buf[start..]).expect("ascii"),
                    format!("{expected_dec:.4}")
                );
            }
        }
    }
}
