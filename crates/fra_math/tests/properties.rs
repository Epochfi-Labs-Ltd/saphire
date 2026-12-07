use fra_math::{
    bps_ceil, civil_from_days, compound_index, days_from_civil, period_rate_from_index, rate_pnl,
    ACCRUAL_DENOMINATOR, BPS_DENOMINATOR, INDEX_SCALE, RATE_SCALE,
};
use proptest::prelude::*;

fn window_rate(prints: &[(u64, u16)]) -> u64 {
    let mut index = INDEX_SCALE;
    let mut days = 0u16;
    for &(rate, days_applied) in prints {
        index = compound_index(index, rate, days_applied).unwrap();
        days += days_applied;
    }
    period_rate_from_index(INDEX_SCALE, index, days).unwrap()
}

proptest! {
    #[test]
    fn index_never_decreases(
        index in INDEX_SCALE..INDEX_SCALE * 1_000_000,
        rate in 0..=RATE_SCALE,
        days in 1u16..=7,
    ) {
        let next = compound_index(index, rate, days).unwrap();
        prop_assert!(next >= index);
        if rate > 0 {
            prop_assert!(next > index);
        }
    }

    #[test]
    fn index_is_monotone_in_rate(
        index in INDEX_SCALE..INDEX_SCALE * 1_000_000,
        low in 0..=RATE_SCALE,
        high in 0..=RATE_SCALE,
        days in 1u16..=7,
    ) {
        let (low, high) = (low.min(high), low.max(high));
        prop_assert!(compound_index(index, low, days).unwrap() <= compound_index(index, high, days).unwrap());
    }

    #[test]
    fn window_rate_within_constant_min_and_max_paths(
        prints in prop::collection::vec((0..=200_000u64, 1u16..=3), 1..90),
    ) {
        let lowest = prints.iter().map(|&(rate, _)| rate).min().unwrap();
        let highest = prints.iter().map(|&(rate, _)| rate).max().unwrap();
        let at_lowest: Vec<_> = prints.iter().map(|&(_, days)| (lowest, days)).collect();
        let at_highest: Vec<_> = prints.iter().map(|&(_, days)| (highest, days)).collect();

        let rate = window_rate(&prints);
        prop_assert!(window_rate(&at_lowest) <= rate);
        prop_assert!(rate <= window_rate(&at_highest));
        prop_assert!(rate + 1 >= lowest);
    }

    #[test]
    fn bps_ceil_is_the_smallest_value_covering_the_exact_amount(
        amount in any::<u64>(),
        bps in 0u16..=(BPS_DENOMINATOR as u16),
    ) {
        let denominator = BPS_DENOMINATOR as u128;
        let exact_times_denominator = amount as u128 * bps as u128;
        let result = bps_ceil(amount, bps).unwrap() as u128;
        prop_assert!(result * denominator >= exact_times_denominator);
        prop_assert!(result == 0 || (result - 1) * denominator < exact_times_denominator);
    }

    #[test]
    fn rate_pnl_truncates_toward_zero(
        notional in 0u64..=10_000_000_000_000,
        rate_a in 0..=RATE_SCALE,
        rate_b in 0..=RATE_SCALE,
        days in 1u16..=400,
    ) {
        let pnl = rate_pnl(notional, rate_a, rate_b, days).unwrap();
        let numerator = notional as i128 * (rate_a as i128 - rate_b as i128) * days as i128;
        let denominator = ACCRUAL_DENOMINATOR as i128;
        prop_assert!(pnl.abs() * denominator <= numerator.abs());
        prop_assert!(numerator.abs() < (pnl.abs() + 1) * denominator);
        prop_assert!(pnl == 0 || pnl.signum() == numerator.signum());
    }

    #[test]
    fn civil_dates_round_trip(days in -700_000i64..=2_900_000) {
        let (year, month, day) = civil_from_days(days);
        prop_assert_eq!(days_from_civil(year, month, day), Ok(days));
    }
}
