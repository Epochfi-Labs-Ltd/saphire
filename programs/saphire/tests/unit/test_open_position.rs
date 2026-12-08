use anchor_lang::{prelude::Pubkey, Space};
use saphire::state::{Market, MarketStatus, Origin, Position, PositionStatus, Reserve, Side};
use solana_signer::Signer;

use crate::fixtures::{
    assert_fails_with, init_test_trader_margin, install_anchor_account, new_funded_trader,
    open_test_position, ts, ts_hm, PositionMarketParams, PositionWorld,
};

const N: u64 = 1_000_000;
const LOCK: u64 = 20_000;
const RESERVE: u64 = 1_000_000_000;

fn world() -> PositionWorld {
    PositionWorld::new(PositionMarketParams::worked_example())
}

#[test]
fn opens_pay_fixed_at_the_quote() {
    let mut world = world();
    let before = world.snapshot();

    let address = open_test_position(&mut world, Side::PayFixed, N);

    let position: Position = world.ctx.fetch(&address);
    assert_eq!(position.market, world.market);
    assert_eq!(position.trader, world.trader.pubkey());
    assert_eq!(position.nonce, 0);
    assert_eq!(position.side, Side::PayFixed);
    assert_eq!(position.notional, N);
    assert_eq!(position.fixed_rate, 40_700);
    assert_eq!(position.trade_date, world.now());
    assert_eq!(position.period_start, ts(2027, 2, 17));
    assert_eq!(position.period_end, ts(2027, 5, 17));
    assert_eq!(position.day_count_days, 89);
    assert_eq!(position.locked_margin, LOCK);
    assert_eq!(position.committed_reserve, LOCK);
    assert_eq!(position.fee_paid, 0);
    assert_eq!(position.origin, Origin::Quote);
    assert_eq!(position.status, PositionStatus::Open);
    assert_eq!((position.settled_amount, position.settled_at), (0, 0));

    let after = world.snapshot();
    assert_eq!(after.margin_balance, before.margin_balance);
    assert_eq!(after.margin_locked, before.margin_locked + LOCK);
    assert_eq!(after.open_positions, before.open_positions + 1);
    assert_eq!(after.reserve_balance, before.reserve_balance);
    assert_eq!(after.reserve_committed, before.reserve_committed + LOCK);
    assert_eq!(after.open_interest, before.open_interest + N);
    assert_eq!(after.position_count, before.position_count + 1);
    assert_eq!(after.margin_vault, before.margin_vault);
    assert_eq!(after.reserve_vault, before.reserve_vault);
    world.assert_mirrors();
}

#[test]
fn opens_receive_fixed_below_mid() {
    let mut world = world();
    let address = open_test_position(&mut world, Side::ReceiveFixed, N);
    let position: Position = world.ctx.fetch(&address);
    assert_eq!(position.side, Side::ReceiveFixed);
    assert_eq!(position.fixed_rate, 39_700);
}

#[test]
fn rolls_month_end_dates() {
    let mut world = world();
    world.set_now(ts_hm(2026, 7, 31, 15, 30));
    world.publish_quote(40_200, 5, 1_000_000_000_000);

    let address = open_test_position(&mut world, Side::PayFixed, N);
    let position: Position = world.ctx.fetch(&address);
    assert_eq!(position.period_start, ts(2026, 10, 30));
    assert_eq!(position.period_end, ts(2027, 1, 29));
    assert_eq!(position.day_count_days, 91);
}

#[test]
fn second_open_uses_next_nonce() {
    let mut world = world();
    let first = open_test_position(&mut world, Side::PayFixed, N);
    let second = open_test_position(&mut world, Side::ReceiveFixed, N);

    assert_eq!(first, world.position_address(0));
    assert_eq!(second, world.position_address(1));
    let position: Position = world.ctx.fetch(&second);
    assert_eq!(position.nonce, 1);

    let snapshot = world.snapshot();
    assert_eq!(snapshot.margin_locked, 2 * LOCK);
    assert_eq!(snapshot.open_positions, 2);
    assert_eq!(snapshot.reserve_committed, 2 * LOCK);
    assert_eq!(snapshot.open_interest, 2 * N);
    assert_eq!(snapshot.position_count, 2);
}

#[test]
fn refuses_when_paused() {
    let mut world = world();
    world.set_paused(true);
    assert_fails_with(world.open_position(Side::PayFixed, N), "ProgramPaused");
}

#[test]
fn refuses_when_market_not_active() {
    for status in [MarketStatus::Halted, MarketStatus::Closed] {
        let mut world = world();
        world.set_market_status(status);
        assert_fails_with(world.open_position(Side::PayFixed, N), "MarketHalted");
    }
}

#[test]
fn refuses_unpublished_quote() {
    let mut world = world();
    world.install_quote(40_200, 5, 1_000_000_000_000, 0);
    assert_fails_with(world.open_position(Side::PayFixed, N), "QuoteStale");
}

#[test]
fn quote_freshness_boundary() {
    let mut world = world();
    let validity = i64::from(world.ctx.fetch::<Market>(&world.market).quote_validity_secs);
    let now = world.now();

    world.install_quote(40_200, 5, 1_000_000_000_000, now - validity - 1);
    assert_fails_with(world.open_position(Side::PayFixed, N), "QuoteStale");

    world.install_quote(40_200, 5, 1_000_000_000_000, now - validity);
    world
        .open_position(Side::PayFixed, N)
        .expect("quote at the validity edge is fresh");
}

#[test]
fn notional_below_market_min() {
    let mut world = world();
    assert_fails_with(
        world.open_position(Side::PayFixed, N - 1),
        "NotionalOutOfBounds",
    );
    world
        .open_position(Side::PayFixed, N)
        .expect("min notional opens");
}

#[test]
fn notional_above_market_max() {
    let mut world = world();
    world.update_market(|market| market.max_notional = 2 * N);
    assert_fails_with(
        world.open_position(Side::PayFixed, 2 * N + 1),
        "NotionalOutOfBounds",
    );
    world
        .open_position(Side::PayFixed, 2 * N)
        .expect("max notional opens");
}

#[test]
fn notional_above_quote_max() {
    let mut world = world();
    world.publish_quote(40_200, 5, 3 * N / 2);
    assert_fails_with(
        world.open_position(Side::PayFixed, 3 * N / 2 + 1),
        "NotionalOutOfBounds",
    );
    world
        .open_position(Side::PayFixed, 3 * N / 2)
        .expect("quote max opens");
}

#[test]
fn open_interest_cap_boundary() {
    let mut world = world();
    world.update_market(|market| {
        market.open_interest = N / 2;
        market.open_interest_cap = N / 2 + N;
    });
    assert_fails_with(
        world.open_position(Side::PayFixed, N + 1),
        "OpenInterestCap",
    );
    world
        .open_position(Side::PayFixed, N)
        .expect("open to the cap");
}

#[test]
fn free_margin_boundary() {
    let mut world = world();
    let deposit = world.snapshot().margin_balance;
    let exact = deposit * 10_000 / 200;
    assert_fails_with(
        world.open_position(Side::PayFixed, exact + 1),
        "InsufficientFreeMargin",
    );
    world
        .open_position(Side::PayFixed, exact)
        .expect("lock equal to free margin");
    assert_eq!(world.snapshot().margin_locked, deposit);
}

#[test]
fn reserve_boundary() {
    let mut world = world();
    world.set_reserve_committed(RESERVE - LOCK + 1);
    assert_fails_with(
        world.open_position(Side::PayFixed, N),
        "InsufficientReserve",
    );
    world.set_reserve_committed(RESERVE - LOCK);
    world
        .open_position(Side::PayFixed, N)
        .expect("commit equal to free reserve");
    let reserve: Reserve = world.ctx.fetch(&world.reserve);
    assert_eq!(reserve.committed, RESERVE);
}

#[test]
fn refusal_order() {
    let mut world = world();
    world.install_quote(40_200, 5, 1_000_000_000_000, 0);
    world.set_market_status(MarketStatus::Halted);
    world.set_paused(true);
    assert_fails_with(world.open_position(Side::PayFixed, 0), "ProgramPaused");

    world.set_paused(false);
    assert_fails_with(world.open_position(Side::PayFixed, 0), "MarketHalted");

    world.set_market_status(MarketStatus::Active);
    assert_fails_with(world.open_position(Side::PayFixed, 0), "QuoteStale");
}

#[test]
fn refuses_reserve_not_derived_from_market() {
    let mut world = world();
    let reserve: Reserve = world.ctx.fetch(&world.reserve);
    let fake = Pubkey::new_unique();
    install_anchor_account(&mut world.ctx, fake, &reserve, 8 + Reserve::INIT_SPACE);

    let mut accounts = world.open_position_accounts();
    accounts.reserve = fake;
    let trader = world.trader.insecure_clone();
    assert_fails_with(
        world.send_open_position(&trader, accounts, Side::PayFixed, N),
        "ConstraintSeeds",
    );
}

#[test]
fn refuses_quote_not_derived_from_market() {
    let mut world = world();
    let fake = Pubkey::new_unique();
    let quote: saphire::state::Quote = world.ctx.fetch(&world.quote);
    install_anchor_account(&mut world.ctx, fake, &quote, crate::fixtures::QUOTE_SPACE);

    let mut accounts = world.open_position_accounts();
    accounts.quote = fake;
    let trader = world.trader.insecure_clone();
    assert_fails_with(
        world.send_open_position(&trader, accounts, Side::PayFixed, N),
        "ConstraintSeeds",
    );
}

#[test]
fn refuses_another_traders_margin() {
    let mut world = world();
    let other = new_funded_trader(&mut world.ctx);
    init_test_trader_margin(&mut world.ctx, &other, world.market, world.mint)
        .expect("init_trader_margin failed");

    let mut accounts = world.open_position_accounts();
    accounts.trader = other.pubkey();
    accounts.position = world.position_address_for(&other.pubkey(), 0);
    assert_fails_with(
        world.send_open_position(&other, accounts, Side::PayFixed, N),
        "ConstraintSeeds",
    );
}
