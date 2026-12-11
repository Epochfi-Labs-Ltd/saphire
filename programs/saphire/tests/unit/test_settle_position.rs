use anchor_lang::{prelude::Pubkey, Space};
use saphire::state::{Fixing, MarketStatus, Position, PositionStatus, Side, Trader};
use solana_signer::Signer;

use crate::fixtures::{
    admit_trader::eligibility_pda, assert_fails_with, close_test_position,
    fixing::fixing_addresses, init_test_trader_margin, install_anchor_account, new_funded_trader,
    open_test_position, settle_position_instruction, settle_test_position, trader_margin_addresses,
    unwind_test_position, PositionMarketParams, PositionWorld,
};

const N: u64 = 1_000_000;
const LOCK: u64 = 20_000;
const FIXING_RATE: u64 = 43_000;

fn world() -> PositionWorld {
    PositionWorld::new(PositionMarketParams::worked_example())
}

fn period_end(
    world: &PositionWorld,
    position: Pubkey,
) -> i64 {
    world.ctx.fetch::<Position>(&position).period_end
}

fn fixed(
    side: Side,
    rate: u64,
) -> (PositionWorld, Pubkey) {
    let mut world = world();
    let position = open_test_position(&mut world, side, N);
    let end = period_end(&world, position);
    world.set_now(end);
    world
        .publish_fixing(position, rate)
        .expect("publish_fixing failed");
    (world, position)
}

fn settle_and_check(
    world: &mut PositionWorld,
    position: Pubkey,
    expected_net: i64,
) {
    let before = world.snapshot();
    settle_test_position(world, position);
    let after = world.snapshot();

    let settled: Position = world.ctx.fetch(&position);
    assert_eq!(settled.status, PositionStatus::Settled);
    assert_eq!(settled.settled_amount, expected_net);
    assert_eq!(settled.settled_at, world.now());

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
    assert_eq!(after.margin_locked, before.margin_locked - LOCK);
    assert_eq!(after.open_positions, before.open_positions - 1);
    assert_eq!(after.reserve_committed, before.reserve_committed - LOCK);
    assert_eq!(after.open_interest, before.open_interest - N);
    assert_eq!(after.trader_tokens, before.trader_tokens);
    world.assert_mirrors();
}

#[test]
fn worked_example_pays_the_trader() {
    let (mut world, position) = fixed(Side::PayFixed, FIXING_RATE);
    settle_and_check(&mut world, position, 568);
}

#[test]
fn receive_fixed_pays_the_reserve() {
    let (mut world, position) = fixed(Side::ReceiveFixed, 42_000);
    settle_and_check(&mut world, position, -568);
}

#[test]
fn fixing_at_the_fixed_rate_moves_nothing() {
    let (mut world, position) = fixed(Side::PayFixed, 40_700);
    settle_and_check(&mut world, position, 0);
}

#[test]
fn gain_is_capped_at_committed_reserve() {
    let (mut world, position) = fixed(Side::PayFixed, 300_000);
    settle_and_check(&mut world, position, LOCK as i64);
}

#[test]
fn loss_is_capped_at_locked_margin() {
    let (mut world, position) = fixed(Side::ReceiveFixed, 200_000);
    settle_and_check(&mut world, position, -(LOCK as i64));
}

#[test]
fn refuses_without_a_fixing() {
    let mut world = world();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    let end = period_end(&world, position);
    world.set_now(end);
    assert_fails_with(world.settle_position(position), "AccountNotInitialized");
}

#[test]
fn refuses_a_fixing_for_another_period() {
    let (mut world, position) = fixed(Side::PayFixed, FIXING_RATE);
    let terms: Position = world.ctx.fetch(&position);
    let (other, bump) = fixing_addresses(
        &world.ctx.program_id,
        &world.market,
        terms.period_start,
        terms.period_end + 86_400,
    );
    let fixing = Fixing {
        market: world.market,
        period_start: terms.period_start,
        period_end: terms.period_end + 86_400,
        rate: FIXING_RATE,
        published_at: world.now(),
        source_hash: [7; 32],
        bump,
    };
    install_anchor_account(&mut world.ctx, other, &fixing, 8 + Fixing::INIT_SPACE);

    let mut accounts = world.settle_position_accounts(position);
    accounts.fixing = other;
    let instruction = settle_position_instruction(world.ctx.program_id, accounts);
    assert_fails_with(world.send_instruction(instruction, &[]), "ConstraintSeeds");
}

#[test]
fn refuses_before_period_end() {
    let mut world = world();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    world.install_fixing(position, FIXING_RATE);
    let end = period_end(&world, position);

    world.set_now(end - 1);
    let before = world.snapshot();
    assert_fails_with(world.settle_position(position), "PeriodNotEnded");
    assert_eq!(world.snapshot(), before);

    world.set_now(end);
    settle_test_position(&mut world, position);
}

#[test]
fn refuses_a_second_settle() {
    let (mut world, position) = fixed(Side::PayFixed, FIXING_RATE);
    settle_test_position(&mut world, position);
    assert_fails_with(world.settle_position(position), "NotOpen");
}

#[test]
fn refuses_a_closed_position() {
    let mut world = world();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    close_test_position(&mut world, position);
    let end = period_end(&world, position);
    world.set_now(end);
    world
        .publish_fixing(position, FIXING_RATE)
        .expect("publish_fixing failed");
    assert_fails_with(world.settle_position(position), "NotOpen");
}

#[test]
fn refuses_an_unwound_position() {
    let mut world = world();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    let grace_end = world.grace_end(position);
    world.set_now(grace_end);
    unwind_test_position(&mut world, position);
    world
        .publish_fixing(position, FIXING_RATE)
        .expect("publish_fixing failed");
    assert_fails_with(world.settle_position(position), "NotOpen");
}

#[test]
fn allowed_while_halted_or_paused() {
    let (mut world, position) = fixed(Side::PayFixed, FIXING_RATE);
    world.set_market_status(MarketStatus::Halted);
    world.set_paused(true);
    settle_and_check(&mut world, position, 568);
}

#[test]
fn settles_a_suspended_trader() {
    let (mut world, position) = fixed(Side::PayFixed, FIXING_RATE);
    let (eligibility, bump) =
        eligibility_pda(&world.ctx.program_id, &world.market, &world.trader.pubkey());
    let suspended = Trader {
        is_allowed: false,
        bump,
    };
    install_anchor_account(
        &mut world.ctx,
        eligibility,
        &suspended,
        8 + Trader::INIT_SPACE,
    );
    settle_and_check(&mut world, position, 568);
}

#[test]
fn refuses_another_traders_margin() {
    let (mut world, position) = fixed(Side::PayFixed, FIXING_RATE);
    let other = new_funded_trader(&mut world.ctx);
    init_test_trader_margin(&mut world.ctx, &other, world.market, world.mint)
        .expect("init_trader_margin failed");
    let other_margin = trader_margin_addresses(
        &world.ctx.program_id,
        &world.market,
        &other.pubkey(),
        &world.mint,
    );

    let mut accounts = world.settle_position_accounts(position);
    accounts.trader_margin = other_margin.trader_margin;
    accounts.margin_vault = other_margin.margin_vault;
    let instruction = settle_position_instruction(world.ctx.program_id, accounts);
    assert_fails_with(world.send_instruction(instruction, &[]), "ConstraintSeeds");
}

#[test]
fn settles_one_of_two_positions() {
    let mut world = world();
    let first = open_test_position(&mut world, Side::PayFixed, N);
    let second = open_test_position(&mut world, Side::ReceiveFixed, 2 * N);
    let end = period_end(&world, first);
    world.set_now(end);
    world
        .publish_fixing(first, FIXING_RATE)
        .expect("publish_fixing failed");
    settle_and_check(&mut world, first, 568);

    let snapshot = world.snapshot();
    assert_eq!(snapshot.margin_locked, 2 * LOCK);
    assert_eq!(snapshot.open_positions, 1);
    assert_eq!(snapshot.reserve_committed, 2 * LOCK);
    assert_eq!(snapshot.open_interest, 2 * N);
    let open: Position = world.ctx.fetch(&second);
    assert_eq!(open.status, PositionStatus::Open);
}
