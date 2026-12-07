//! # fra_math
//!
//! Pure maths for Saphire forward rate agreements: quoting, margin rounding, PnL, period dates
//! and the compounded daily rate index. It has no Solana dependencies and no floats, so the
//! program, keeper and tests all compute the same numbers.
//!
//! ## Units
//! | Quantity | Type | Scale |
//! | --- | --- | --- |
//! | amounts | `u64` | settlement-token base units |
//! | rates | `u64` | [`RATE_UNITS_PER_PERCENT`] = 1%: 4.07% = `40_700`, [`RATE_UNITS_PER_BP`] = 1 bp, [`RATE_SCALE`] = 100% |
//! | bps | `u16` | 1 bp = 0.01%, [`BPS_DENOMINATOR`] = 100% |
//! | dates | `i64` | Unix seconds; period dates are UTC midnights |
//! | index | `u128` | [`INDEX_SCALE`] = 1.0 |
//!
//! ## Rounding (one rule, here only)
//! Locks, commits and fees round **up** ([`bps_ceil`]): the program never under-collateralises.
//! PnL truncates **toward zero** ([`rate_pnl`]): the program never pays out a fraction it did not earn.
//! Index accrual and window rates round **down**.

#![cfg_attr(not(test), no_std)]

mod dates;
mod error;
mod fra;
mod index;
mod pricing;
mod rounding;
mod wide;

pub use dates::*;
pub use error::FraMathError;
pub use fra::*;
pub use index::*;
pub use pricing::*;
pub use rounding::*;

pub type Result<T> = core::result::Result<T, FraMathError>;

// ---- Time ----

pub const SECONDS_PER_DAY: i64 = 86_400;
/// ACT/360 day-count denominator.
pub const DAY_COUNT_BASIS: u64 = 360;

// ---- Basis points (u16 fields: margins, spreads, fees) ----

/// Basis points in 1.0 (100%).
pub const BPS_DENOMINATOR: u64 = 10_000;

// ---- Rates (u64, 10⁴ per percent) ----

/// Rate value of one basis point.
pub const RATE_UNITS_PER_BP: u64 = 100;
/// Rate value of one percent: 4.07% = `40_700`.
pub const RATE_UNITS_PER_PERCENT: u64 = 100 * RATE_UNITS_PER_BP;
/// Rate value of 100% (1.0).
pub const RATE_SCALE: u64 = BPS_DENOMINATOR * RATE_UNITS_PER_BP;
/// Divisor turning `rate · days` into a fraction of notional under ACT/360:
/// `notional · rate · days / ACCRUAL_DENOMINATOR`.
pub const ACCRUAL_DENOMINATOR: u64 = RATE_SCALE * DAY_COUNT_BASIS;

// ---- Rate index (u128) ----

/// Index value of 1.0, the starting index of every market.
pub const INDEX_SCALE: u128 = 1_000_000_000_000_000_000;

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn scales_agree() {
        assert_eq!(RATE_UNITS_PER_PERCENT, 10_000);
        assert_eq!(RATE_SCALE, 1_000_000);
        assert_eq!(RATE_SCALE, 100 * RATE_UNITS_PER_PERCENT);
        assert_eq!(ACCRUAL_DENOMINATOR, 360_000_000);
        assert_eq!(INDEX_SCALE, 10u128.pow(18));
    }
}
