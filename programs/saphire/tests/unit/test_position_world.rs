use fra_math::{derive_period, year_fraction_days, WeekendOnly, SECONDS_PER_DAY};
use saphire::state::{
    Config, Fixing, Market, MarketStatus, Position, Quote, Reserve, Side, TraderMargin,
};

use crate::fixtures::{open_test_position, ts, PositionMarketParams, PositionWorld};

#[test]
fn position_world_builds() {
    let params = PositionMarketParams::worked_example();
    let world = PositionWorld::new(params.clone());

    assert_eq!(world.now(), params.now);

    let market: Market = world.ctx.fetch(&world.market);
    assert_eq!(market.status, MarketStatus::Active);
    assert_eq!(market.min_notional, 1_000_000);

    let quote: Quote = world.ctx.fetch(&world.quote);
    assert_eq!(quote.market, world.market);
    assert_eq!(quote.fixed_mid, 40_200);
    assert_eq!(quote.half_spread_bps, 5);
    assert_eq!(quote.published_at, params.now);

    let reserve: Reserve = world.ctx.fetch(&world.reserve);
    assert_eq!(reserve.balance, params.reserve_funding);
    assert_eq!(reserve.committed, 0);

    let margin: TraderMargin = world.ctx.fetch(&world.trader_margin);
    assert_eq!(margin.balance, params.trader_deposit);
    assert_eq!(margin.locked, 0);

    world.assert_mirrors();
}

#[test]
fn worked_example_period_is_89_days() {
    let params = PositionMarketParams::worked_example();
    let (start, end) = derive_period(params.now, 3, 3, &WeekendOnly).unwrap();
    assert_eq!(start, ts(2027, 2, 17));
    assert_eq!(end, ts(2027, 5, 17));
    assert_eq!(year_fraction_days(start, end), Ok(89));
}

#[test]
fn state_levers() {
    let mut world = PositionWorld::new(PositionMarketParams::worked_example());

    world.set_paused(true);
    let config: Config = world.ctx.fetch(&world.config);
    assert!(config.paused);

    world.set_market_status(MarketStatus::Halted);
    let market: Market = world.ctx.fetch(&world.market);
    assert_eq!(market.status, MarketStatus::Halted);

    world.set_reserve_committed(123);
    let reserve: Reserve = world.ctx.fetch(&world.reserve);
    assert_eq!(reserve.committed, 123);

    let later = world.now() + 60;
    world.set_now(later);
    world.publish_quote(41_000, 3, 5_000_000);
    let quote: Quote = world.ctx.fetch(&world.quote);
    assert_eq!((quote.fixed_mid, quote.published_at), (41_000, later));

    world.fund_reserve(500);
    world.assert_mirrors();
}

#[test]
fn fixing_helpers_point_at_the_published_fixing() {
    let mut world = PositionWorld::new(PositionMarketParams::worked_example());
    let position = open_test_position(&mut world, Side::PayFixed, 1_000_000);

    assert_eq!(
        world.grace_end(position),
        ts(2027, 5, 17) + 5 * SECONDS_PER_DAY
    );

    world.set_now(ts(2027, 5, 17));
    world
        .publish_fixing(position, 43_000)
        .expect("publish_fixing failed");
    let fixing: Fixing = world.ctx.fetch(&world.fixing_address(position));
    assert_eq!(fixing.market, world.market);
    assert_eq!(fixing.rate, 43_000);
}

#[test]
fn install_fixing_matches_a_published_fixing() {
    let mut world = PositionWorld::new(PositionMarketParams::worked_example());
    let position = open_test_position(&mut world, Side::PayFixed, 1_000_000);

    world.install_fixing(position, 43_000);
    let fixing: Fixing = world.ctx.fetch(&world.fixing_address(position));
    let terms: Position = world.ctx.fetch(&position);
    assert_eq!(fixing.market, world.market);
    assert_eq!(fixing.period_start, terms.period_start);
    assert_eq!(fixing.period_end, terms.period_end);
    assert_eq!(fixing.rate, 43_000);
}
