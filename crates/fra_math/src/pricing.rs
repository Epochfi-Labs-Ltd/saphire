use crate::{FraMathError, Result, ACCRUAL_DENOMINATOR, RATE_UNITS_PER_BP};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    PayFixed,
    ReceiveFixed,
}

impl Side {
    pub fn opposite(self) -> Self {
        match self {
            Self::PayFixed => Self::ReceiveFixed,
            Self::ReceiveFixed => Self::PayFixed,
        }
    }
}

pub fn compute_fixed_rate(
    mid: u64,
    half_spread_bps: u16,
    side: Side,
) -> Result<u64> {
    let spread = half_spread_bps as u64 * RATE_UNITS_PER_BP;
    match side {
        Side::PayFixed => mid.checked_add(spread).ok_or(FraMathError::Overflow),
        Side::ReceiveFixed => mid.checked_sub(spread).ok_or(FraMathError::RateUnderflow),
    }
}

pub fn rate_pnl(
    notional: u64,
    rate_a: u64,
    rate_b: u64,
    days: u16,
) -> Result<i128> {
    let rate_difference = rate_a as i128 - rate_b as i128;
    let numerator = (notional as i128)
        .checked_mul(rate_difference)
        .and_then(|value| value.checked_mul(days as i128))
        .ok_or(FraMathError::Overflow)?;
    Ok(numerator / ACCRUAL_DENOMINATOR as i128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trader_crosses_the_spread() {
        assert_eq!(compute_fixed_rate(40_200, 5, Side::PayFixed), Ok(40_700));
        assert_eq!(
            compute_fixed_rate(40_200, 5, Side::ReceiveFixed),
            Ok(39_700)
        );
        assert_eq!(compute_fixed_rate(40_200, 0, Side::PayFixed), Ok(40_200));
    }

    #[test]
    fn spread_larger_than_mid_is_rejected() {
        assert_eq!(
            compute_fixed_rate(400, 5, Side::ReceiveFixed),
            Err(FraMathError::RateUnderflow)
        );
        assert_eq!(
            compute_fixed_rate(u64::MAX, 1, Side::PayFixed),
            Err(FraMathError::Overflow)
        );
    }

    #[test]
    fn pnl_truncates_toward_zero_for_both_signs() {
        assert_eq!(rate_pnl(1, 2, 1, 1), Ok(0));
        assert_eq!(rate_pnl(1, 1, 2, 1), Ok(0));
        assert_eq!(rate_pnl(1_000_000, 100, 0, 90), Ok(25));
        assert_eq!(rate_pnl(999_999, 100, 0, 90), Ok(24));
        assert_eq!(rate_pnl(999_999, 0, 100, 90), Ok(-24));
    }

    #[test]
    fn pnl_is_antisymmetric() {
        let forward = rate_pnl(123_456_789, 43_000, 40_700, 89).unwrap();
        let reverse = rate_pnl(123_456_789, 40_700, 43_000, 89).unwrap();
        assert_eq!(forward, -reverse);
    }
}
