use fra_math::SECONDS_PER_DAY;
use saphire::state::{MarketStatus, Origin, Position, PositionStatus, Side};
use solana_keypair::Keypair;
use solana_signer::Signer;

use crate::fixtures::{
    assert_fails_with, open_position_signed_instruction, open_signed_test_position, ts,
    PositionMarketParams, PositionWorld,
};

const N: u64 = 1_000_000;
const LOCK: u64 = 20_000;
const RESERVE: u64 = 1_000_000_000;

fn world() -> PositionWorld {
    PositionWorld::new(PositionMarketParams::worked_example())
}

#[test]
fn opens_at_the_deal_terms() {
    let mut world = world();
    let before = world.snapshot();
    let deal = world.deal(Side::PayFixed, N);

    let address = open_signed_test_position(&mut world, deal);

    let position: Position = world.ctx.fetch(&address);
    assert_eq!(position.market, world.market);
    assert_eq!(position.trader, world.trader.pubkey());
    assert_eq!(position.nonce, 0);
    assert_eq!(position.side, Side::PayFixed);
    assert_eq!(position.notional, N);
    assert_eq!(position.fixed_rate, deal.fixed_rate);
    assert_eq!(position.trade_date, world.now());
    assert_eq!(position.period_start, ts(2027, 2, 17));
    assert_eq!(position.period_end, ts(2027, 5, 17));
    assert_eq!(position.day_count_days, 89);
    assert_eq!(position.locked_margin, LOCK);
    assert_eq!(position.committed_reserve, LOCK);
    assert_eq!(position.fee_paid, 0);
    assert_eq!(position.origin, Origin::Rfq);
    assert_eq!(position.status, PositionStatus::Open);

    let after = world.snapshot();
    assert_eq!(after.margin_balance, before.margin_balance);
    assert_eq!(after.margin_locked, before.margin_locked + LOCK);
    assert_eq!(after.open_positions, before.open_positions + 1);
    assert_eq!(after.reserve_committed, before.reserve_committed + LOCK);
    assert_eq!(after.open_interest, before.open_interest + N);
    assert_eq!(after.position_count, before.position_count + 1);
    world.assert_mirrors();
}

#[test]
fn ignores_an_unpublished_quote() {
    let mut world = world();
    world.install_quote(40_200, 5, 1_000_000_000_000, 0);
    let deal = world.deal(Side::ReceiveFixed, N);
    open_signed_test_position(&mut world, deal);
}

#[test]
fn ignores_the_quote_size_cap() {
    let mut world = world();
    world.publish_quote(40_200, 5, N / 2);
    let deal = world.deal(Side::PayFixed, N);
    open_signed_test_position(&mut world, deal);
}

#[test]
fn refuses_at_expiry() {
    let mut world = world();
    let mut deal = world.deal(Side::PayFixed, N);
    deal.expires_at = world.now();
    assert_fails_with(world.open_position_signed(deal), "OfferExpired");
    deal.expires_at = world.now() + 1;
    world
        .open_position_signed(deal)
        .expect("one second before expiry");
}

#[test]
fn refuses_once_the_period_has_started() {
    let mut world = world();
    let mut deal = world.deal(Side::PayFixed, N);
    world.set_now(deal.period_start);
    deal.expires_at = deal.period_start + 60;
    assert_fails_with(world.open_position_signed(deal), "PeriodStarted");
}

#[test]
fn refuses_dates_off_the_market_period() {
    let mut world = world();
    let deal = world.deal(Side::PayFixed, N);
    for (start_shift, end_shift) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let mut bad = deal;
        bad.period_start += start_shift * SECONDS_PER_DAY;
        bad.period_end += end_shift * SECONDS_PER_DAY;
        assert_fails_with(world.open_position_signed(bad), "BadPeriod");
    }
}

#[test]
fn refuses_without_the_operator_signature() {
    let mut world = world();
    let deal = world.deal(Side::PayFixed, N);
    let mut instruction = open_position_signed_instruction(
        world.ctx.program_id,
        world.open_position_signed_accounts(),
        deal,
    );
    let operator = world.operator.pubkey();
    instruction
        .accounts
        .iter_mut()
        .find(|meta| meta.pubkey == operator)
        .unwrap()
        .is_signer = false;
    let trader = world.trader.insecure_clone();
    assert_fails_with(
        world.send_instruction(instruction, &[&trader]),
        "AccountNotSigner",
    );
}

#[test]
fn refuses_a_non_operator_co_signer() {
    let mut world = world();
    let deal = world.deal(Side::PayFixed, N);
    let impostor = Keypair::new();
    let mut accounts = world.open_position_signed_accounts();
    accounts.operator = impostor.pubkey();
    let instruction = open_position_signed_instruction(world.ctx.program_id, accounts, deal);
    let trader = world.trader.insecure_clone();
    assert_fails_with(
        world.send_instruction(instruction, &[&trader, &impostor]),
        "NotOperator",
    );
}

#[test]
fn refuses_when_paused() {
    let mut world = world();
    world.set_paused(true);
    let deal = world.deal(Side::PayFixed, N);
    assert_fails_with(world.open_position_signed(deal), "ProgramPaused");
}

#[test]
fn refuses_when_market_not_active() {
    let mut world = world();
    world.set_market_status(MarketStatus::Halted);
    let deal = world.deal(Side::PayFixed, N);
    assert_fails_with(world.open_position_signed(deal), "MarketHalted");
}

#[test]
fn refuses_notional_outside_market_bounds() {
    let mut world = world();
    world.update_market(|market| market.max_notional = 2 * N);
    let below = world.deal(Side::PayFixed, N - 1);
    assert_fails_with(world.open_position_signed(below), "NotionalOutOfBounds");
    let above = world.deal(Side::PayFixed, 2 * N + 1);
    assert_fails_with(world.open_position_signed(above), "NotionalOutOfBounds");
}

#[test]
fn refuses_over_the_open_interest_cap() {
    let mut world = world();
    world.update_market(|market| market.open_interest_cap = N);
    let deal = world.deal(Side::PayFixed, N + 1);
    assert_fails_with(world.open_position_signed(deal), "OpenInterestCap");
}

#[test]
fn refuses_without_free_margin() {
    let mut world = world();
    let deposit = world.snapshot().margin_balance;
    let deal = world.deal(Side::PayFixed, deposit * 10_000 / 200 + 1);
    assert_fails_with(world.open_position_signed(deal), "InsufficientFreeMargin");
}

#[test]
fn refuses_without_free_reserve() {
    let mut world = world();
    world.set_reserve_committed(RESERVE - LOCK + 1);
    let deal = world.deal(Side::PayFixed, N);
    assert_fails_with(world.open_position_signed(deal), "InsufficientReserve");
}
