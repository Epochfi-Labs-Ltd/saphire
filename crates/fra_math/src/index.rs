use crate::{wide::mul_div_floor, FraMathError, Result, ACCRUAL_DENOMINATOR, INDEX_SCALE};

pub fn compound_index(
    index: u128,
    rate: u64,
    days_applied: u16,
) -> Result<u128> {
    if index == 0 {
        return Err(FraMathError::InvalidIndex);
    }
    if days_applied == 0 {
        return Err(FraMathError::ZeroDays);
    }
    let accrual = mul_div_floor(
        index,
        rate as u128 * days_applied as u128,
        ACCRUAL_DENOMINATOR as u128,
    )?;
    index.checked_add(accrual).ok_or(FraMathError::Overflow)
}

pub fn period_rate_from_index(
    start_index: u128,
    end_index: u128,
    days: u16,
) -> Result<u64> {
    if start_index == 0 || end_index < start_index {
        return Err(FraMathError::InvalidIndex);
    }
    if days == 0 {
        return Err(FraMathError::ZeroDays);
    }
    let growth = end_index - start_index;
    let denominator = start_index
        .checked_mul(days as u128)
        .ok_or(FraMathError::Overflow)?;
    let rate = mul_div_floor(growth, ACCRUAL_DENOMINATOR as u128, denominator)?;
    u64::try_from(rate).map_err(|_| FraMathError::Overflow)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateIndex {
    pub value: u128,
}

impl Default for RateIndex {
    fn default() -> Self {
        Self::init()
    }
}

impl RateIndex {
    pub fn init() -> Self {
        Self { value: INDEX_SCALE }
    }

    pub fn accrue(
        &mut self,
        rate: u64,
        days_applied: u16,
    ) -> Result<u128> {
        self.value = compound_index(self.value, rate, days_applied)?;
        Ok(self.value)
    }

    pub fn rate_since(
        &self,
        start: RateIndex,
        days: u16,
    ) -> Result<u64> {
        period_rate_from_index(start.value, self.value, days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_day_accrual() {
        assert_eq!(
            compound_index(INDEX_SCALE, 43_000, 1),
            Ok(1_000_119_444_444_444_444)
        );
    }

    #[test]
    fn weekend_print_covers_three_days() {
        let three_days = compound_index(INDEX_SCALE, 43_000, 3).unwrap();
        assert_eq!(three_days, 1_000_358_333_333_333_333);
    }

    #[test]
    fn zero_rate_leaves_index_unchanged() {
        assert_eq!(compound_index(INDEX_SCALE, 0, 5), Ok(INDEX_SCALE));
    }

    #[test]
    fn single_print_round_trips() {
        let end = compound_index(INDEX_SCALE, 43_000, 1).unwrap();
        let rate = period_rate_from_index(INDEX_SCALE, end, 1).unwrap();
        assert!(rate == 43_000 || rate == 42_999, "rate {rate}");
    }

    #[test]
    fn rejects_bad_inputs() {
        assert_eq!(
            compound_index(0, 43_000, 1),
            Err(FraMathError::InvalidIndex)
        );
        assert_eq!(
            compound_index(INDEX_SCALE, 43_000, 0),
            Err(FraMathError::ZeroDays)
        );
        assert_eq!(
            period_rate_from_index(INDEX_SCALE, INDEX_SCALE - 1, 1),
            Err(FraMathError::InvalidIndex)
        );
        assert_eq!(
            period_rate_from_index(0, INDEX_SCALE, 1),
            Err(FraMathError::InvalidIndex)
        );
        assert_eq!(
            period_rate_from_index(INDEX_SCALE, INDEX_SCALE, 0),
            Err(FraMathError::ZeroDays)
        );
    }

    #[test]
    fn rate_index_struct_matches_free_functions() {
        let mut index = RateIndex::init();
        let start = index;
        index.accrue(43_000, 1).unwrap();
        index.accrue(43_000, 3).unwrap();
        let expected =
            compound_index(compound_index(INDEX_SCALE, 43_000, 1).unwrap(), 43_000, 3).unwrap();
        assert_eq!(index.value, expected);
        assert_eq!(
            index.rate_since(start, 4),
            period_rate_from_index(INDEX_SCALE, expected, 4)
        );
    }
}
