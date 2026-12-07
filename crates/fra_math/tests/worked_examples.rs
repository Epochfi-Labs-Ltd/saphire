use fra_math::{
    days_from_civil, days_until, next_business_day, Fra, OpenParams, Quote, RateIndex, Side,
    WeekendOnly, INDEX_SCALE, SECONDS_PER_DAY,
};

fn timestamp(
    year: i64,
    month: u32,
    day: u32,
) -> i64 {
    days_from_civil(year, month, day).unwrap() * SECONDS_PER_DAY
}

const ONE_MILLION_USDC: u64 = 1_000_000_000_000;

#[test]
fn fixed_rate_k_40700() {
    let quote = Quote {
        fixed_mid: 40_200,
        half_spread_bps: 5,
    };
    assert_eq!(quote.rate_for(Side::PayFixed), Ok(40_700));
}

#[test]
fn open_amounts_lock_commit_fee() {
    let fra = Fra::init(Side::PayFixed, 1_000_000, 40_700, 0, 89 * SECONDS_PER_DAY).unwrap();
    let amounts = fra
        .open_amounts(OpenParams {
            initial_margin_bps: 200,
            operator_commit_bps: 200,
            protocol_fee_bps: 1,
        })
        .unwrap();
    assert_eq!(
        (amounts.lock, amounts.commit, amounts.fee),
        (20_000, 20_000, 100)
    );
    assert_eq!(amounts.trader_required(), Ok(20_100));
}

#[test]
fn settlement_568_611_111() {
    let fra = Fra::init(
        Side::PayFixed,
        ONE_MILLION_USDC,
        40_700,
        0,
        89 * SECONDS_PER_DAY,
    )
    .unwrap();
    assert_eq!(fra.trader_pnl(43_000), Ok(568_611_111));
    assert_eq!(
        Fra {
            side: Side::ReceiveFixed,
            ..fra
        }
        .trader_pnl(43_000),
        Ok(-568_611_111)
    );
}

#[test]
fn month_end_roll() {
    let quote = Quote {
        fixed_mid: 40_200,
        half_spread_bps: 5,
    };
    let fra = Fra::at_quote(
        quote,
        Side::PayFixed,
        ONE_MILLION_USDC,
        timestamp(2026, 7, 31) + 9 * 3_600,
        3,
        3,
        &WeekendOnly,
    )
    .unwrap();
    assert_eq!(fra.period_start, timestamp(2026, 10, 30));
    assert_eq!(fra.period_end, timestamp(2027, 1, 29));
    assert_eq!(fra.days, 91);
}

#[test]
fn flat_rate_89_day_round_trip_through_the_index() {
    let period_start = timestamp(2027, 1, 6);
    let period_end = timestamp(2027, 4, 5);
    let fra = Fra::init(
        Side::PayFixed,
        ONE_MILLION_USDC,
        40_700,
        period_start,
        period_end,
    )
    .unwrap();
    assert_eq!(fra.days, 89);

    let start_index = RateIndex::init();
    let mut index = start_index;
    let mut print_date = period_start;
    let mut prints = 0;
    while print_date < period_end {
        let next = next_business_day(print_date, &WeekendOnly).unwrap();
        index
            .accrue(43_000, days_until(print_date, next).unwrap())
            .unwrap();
        print_date = next;
        prints += 1;
    }
    assert_eq!(print_date, period_end);
    assert_eq!(prints, 63);
    assert_eq!(index.value, 1_010_686_056_875_539_596);
    assert!(index.value > INDEX_SCALE);

    let realised = index.rate_since(start_index, fra.days).unwrap();
    assert_eq!(realised, 43_224);
    assert_eq!(fra.trader_pnl(realised), Ok(623_988_888));
}
