use crate::{FraMathError, Result, BPS_DENOMINATOR};

pub fn bps_ceil(
    amount: u64,
    bps: u16,
) -> Result<u64> {
    let denominator = BPS_DENOMINATOR as u128;
    let scaled = amount as u128 * bps as u128;
    let rounded_up = scaled.div_ceil(denominator);
    u64::try_from(rounded_up).map_err(|_| FraMathError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_up_only_when_there_is_a_remainder() {
        assert_eq!(bps_ceil(1_000_000, 200), Ok(20_000));
        assert_eq!(bps_ceil(1, 1), Ok(1));
        assert_eq!(bps_ceil(9_999, 1), Ok(1));
        assert_eq!(bps_ceil(10_001, 1), Ok(2));
        assert_eq!(bps_ceil(0, 500), Ok(0));
        assert_eq!(bps_ceil(12_345, 0), Ok(0));
    }

    #[test]
    fn fails_when_result_exceeds_u64() {
        assert_eq!(bps_ceil(u64::MAX, 10_000), Ok(u64::MAX));
        assert_eq!(bps_ceil(u64::MAX, 10_001), Err(FraMathError::Overflow));
    }
}
