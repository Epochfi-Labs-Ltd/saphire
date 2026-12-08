use anchor_lang::prelude::Pubkey;
use saphire::state::{MarketStatus, Position, PositionStatus, Side};
use solana_signer::Signer;

use crate::fixtures::{
    assert_fails_with, close_position_instruction, close_test_position, new_funded_trader,
    open_test_position, PositionMarketParams, PositionWorld,
};

const N: u64 = 1_000_000;
const LOCK: u64 = 20_000;
const QUOTE_MAX: u64 = 1_000_000_000_000;

fn world() -> PositionWorld {
    PositionWorld::new(PositionMarketParams::worked_example())
}

fn opened(side: Side) -> (PositionWorld, Pubkey) {
    let mut world = world();
    let position = open_test_position(&mut world, side, N);
    (world, position)
}

fn close_and_check(
    world: &mut PositionWorld,
    position: Pubkey,
    expected_net: i64,
) {
    let before = world.snapshot();
    close_test_position(world, position);
    let after = world.snapshot();

    let closed: Position = world.ctx.fetch(&position);
    assert_eq!(closed.status, PositionStatus::Closed);
    assert_eq!(closed.settled_amount, expected_net);
    assert_eq!(closed.settled_at, world.now());

    let delta = |after: u64, before: u64| after as i64 - before as i64;
    assert_eq!(
        delta(after.margin_balance, before.margin_balance),
        expected_net
    );
    assert_eq!(delta(after.margin_vault, before.margin_vault), expected_net);
    assert_eq!(
        delta(after.reserve_balance, before.reserve_balance),
        -expected_net
    );
    assert_eq!(
        delta(after.reserve_vault, before.reserve_vault),
        -expected_net
    );
    assert_eq!(after.trader_tokens, before.trader_tokens);
    world.assert_mirrors();
}

#[test]
fn closes_at_the_opposite_side_of_the_same_quote() {
    let (mut world, position) = opened(Side::PayFixed);
    close_and_check(&mut world, position, -247);
}

#[test]
fn loss_moves_margin_to_reserve() {
    let (mut world, position) = opened(Side::ReceiveFixed);
    world.publish_quote(41_200, 5, QUOTE_MAX);
    close_and_check(&mut world, position, -494);
}

#[test]
fn gain_moves_reserve_to_margin() {
    let (mut world, position) = opened(Side::PayFixed);
    world.publish_quote(42_200, 5, QUOTE_MAX);
    close_and_check(&mut world, position, 247);
}

#[test]
fn loss_is_capped_at_locked_margin() {
    let mut world = world();
    world.publish_quote(200_000, 5, QUOTE_MAX);
    let position = open_test_position(&mut world, Side::PayFixed, N);
    world.publish_quote(500, 5, QUOTE_MAX);
    close_and_check(&mut world, position, -(LOCK as i64));
}

#[test]
fn gain_is_capped_at_committed_reserve() {
    let (mut world, position) = opened(Side::PayFixed);
    world.publish_quote(300_000, 5, QUOTE_MAX);
    close_and_check(&mut world, position, LOCK as i64);
}

#[test]
fn releases_locks_commit_and_open_interest() {
    let mut world = world();
    let before_open = world.snapshot();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    close_test_position(&mut world, position);
    let after = world.snapshot();

    assert_eq!(after.margin_locked, before_open.margin_locked);
    assert_eq!(after.open_positions, before_open.open_positions);
    assert_eq!(after.reserve_committed, before_open.reserve_committed);
    assert_eq!(after.open_interest, before_open.open_interest);
    assert_eq!(after.position_count, before_open.position_count + 1);
}

#[test]
fn closes_one_of_two_positions() {
    let mut world = world();
    let first = open_test_position(&mut world, Side::PayFixed, N);
    let second = open_test_position(&mut world, Side::ReceiveFixed, 2 * N);
    close_test_position(&mut world, first);

    let snapshot = world.snapshot();
    assert_eq!(snapshot.margin_locked, 2 * LOCK);
    assert_eq!(snapshot.open_positions, 1);
    assert_eq!(snapshot.reserve_committed, 2 * LOCK);
    assert_eq!(snapshot.open_interest, 2 * N);
    let open: Position = world.ctx.fetch(&second);
    assert_eq!(open.status, PositionStatus::Open);
}

#[test]
fn allowed_while_halted_or_paused() {
    let (mut world, position) = opened(Side::PayFixed);
    world.set_market_status(MarketStatus::Halted);
    world.set_paused(true);
    close_test_position(&mut world, position);
}

#[test]
fn refuses_another_signer() {
    let (mut world, position) = opened(Side::PayFixed);
    let other = new_funded_trader(&mut world.ctx);
    let mut accounts = world.close_position_accounts(position);
    accounts.trader = other.pubkey();
    let instruction = close_position_instruction(world.ctx.program_id, accounts);
    assert_fails_with(world.send_instruction(instruction, &[&other]), "NotTrader");
}

#[test]
fn refuses_a_second_close() {
    let (mut world, position) = opened(Side::PayFixed);
    close_test_position(&mut world, position);
    assert_fails_with(world.close_position(position), "NotOpen");
}

#[test]
fn refuses_at_period_end() {
    let (mut world, position) = opened(Side::PayFixed);
    let period_end = world.ctx.fetch::<Position>(&position).period_end;

    world.set_now(period_end - 1);
    world.publish_quote(40_200, 5, QUOTE_MAX);
    let before_end = world.snapshot();

    world.set_now(period_end);
    world.publish_quote(40_200, 5, QUOTE_MAX);
    assert_fails_with(world.close_position(position), "UseSettle");
    assert_eq!(world.snapshot(), before_end);

    world.set_now(period_end - 1);
    world.publish_quote(40_200, 5, QUOTE_MAX);
    close_test_position(&mut world, position);
}

#[test]
fn refuses_a_stale_quote() {
    let (mut world, position) = opened(Side::PayFixed);
    let validity = 86_400;
    let now = world.now();
    world.set_now(now + validity + 1);
    assert_fails_with(world.close_position(position), "QuoteStale");
}
