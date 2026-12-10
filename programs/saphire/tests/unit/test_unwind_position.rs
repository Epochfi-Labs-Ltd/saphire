use anchor_lang::prelude::Pubkey;
use saphire::state::{MarketStatus, Position, PositionStatus, Side};
use solana_signer::Signer;

use crate::fixtures::{
    assert_fails_with, close_test_position, create_test_market, fixing::fixing_addresses,
    init_test_trader_margin, market_addresses, new_funded_trader, open_test_position,
    trader_margin_addresses, unwind_position_instruction, unwind_test_position,
    PositionMarketParams, PositionWorld,
};

const N: u64 = 1_000_000;
const LOCK: u64 = 20_000;
const FIXING_RATE: u64 = 43_000;

fn world() -> PositionWorld {
    PositionWorld::new(PositionMarketParams::worked_example())
}

fn opened() -> (PositionWorld, Pubkey) {
    let mut world = world();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    (world, position)
}

fn period_end(
    world: &PositionWorld,
    position: Pubkey,
) -> i64 {
    world.ctx.fetch::<Position>(&position).period_end
}

fn after_grace() -> (PositionWorld, Pubkey) {
    let (mut world, position) = opened();
    let grace_end = world.grace_end(position);
    world.set_now(grace_end);
    (world, position)
}

#[test]
fn unwinds_after_grace_without_moving_tokens() {
    let mut world = world();
    let before_open = world.snapshot();
    let position = open_test_position(&mut world, Side::PayFixed, N);
    let grace_end = world.grace_end(position);
    world.set_now(grace_end);
    let before = world.snapshot();

    unwind_test_position(&mut world, position);
    let after = world.snapshot();

    let unwound: Position = world.ctx.fetch(&position);
    assert_eq!(unwound.status, PositionStatus::Unwound);
    assert_eq!(unwound.settled_amount, 0);
    assert_eq!(unwound.settled_at, grace_end);

    assert_eq!(after.margin_locked, before_open.margin_locked);
    assert_eq!(after.open_positions, before_open.open_positions);
    assert_eq!(after.reserve_committed, before_open.reserve_committed);
    assert_eq!(after.open_interest, before_open.open_interest);
    assert_eq!(after.position_count, before.position_count);
    assert_eq!(after.margin_balance, before.margin_balance);
    assert_eq!(after.reserve_balance, before.reserve_balance);
    assert_eq!(after.margin_vault, before.margin_vault);
    assert_eq!(after.reserve_vault, before.reserve_vault);
    assert_eq!(after.trader_tokens, before.trader_tokens);
    world.assert_mirrors();
}

#[test]
fn refuses_before_grace_end() {
    let (mut world, position) = opened();
    let end = period_end(&world, position);
    let grace_end = world.grace_end(position);

    for now in [end, grace_end - 1] {
        world.set_now(now);
        let before = world.snapshot();
        assert_fails_with(world.unwind_position(position), "GraceNotElapsed");
        assert_eq!(world.snapshot(), before);
    }

    world.set_now(grace_end);
    unwind_test_position(&mut world, position);
}

#[test]
fn zero_grace_unwinds_at_period_end() {
    let (mut world, position) = opened();
    world.update_market(|market| market.fixing_grace_days = 0);
    let end = period_end(&world, position);

    world.set_now(end - 1);
    assert_fails_with(world.unwind_position(position), "GraceNotElapsed");
    world.set_now(end);
    unwind_test_position(&mut world, position);
}

#[test]
fn refuses_when_a_fixing_exists() {
    let (mut world, position) = opened();
    world.set_now(period_end(&world, position));
    world
        .publish_fixing(position, FIXING_RATE)
        .expect("publish_fixing failed");

    let grace_end = world.grace_end(position);
    world.set_now(grace_end);
    let before = world.snapshot();
    assert_fails_with(world.unwind_position(position), "FixingExists");
    assert_eq!(world.snapshot(), before);
}

#[test]
fn lamports_at_the_fixing_address_do_not_block() {
    let (mut world, position) = after_grace();
    let fixing = world.fixing_address(position);
    world
        .ctx
        .svm
        .airdrop(&fixing, 1_000_000)
        .expect("airdrop failed");
    unwind_test_position(&mut world, position);
}

#[test]
fn refuses_a_wrong_fixing_address() {
    let (mut world, position) = after_grace();
    let terms: Position = world.ctx.fetch(&position);
    let (other_period, _) = fixing_addresses(
        &world.ctx.program_id,
        &world.market,
        terms.period_start,
        terms.period_end + 86_400,
    );

    for fixing in [Pubkey::new_unique(), other_period] {
        let mut accounts = world.unwind_position_accounts(position);
        accounts.fixing = fixing;
        let instruction = unwind_position_instruction(world.ctx.program_id, accounts);
        assert_fails_with(world.send_instruction(instruction, &[]), "BadFixingAddress");
    }
}

#[test]
fn refuses_a_second_unwind() {
    let (mut world, position) = after_grace();
    unwind_test_position(&mut world, position);
    assert_fails_with(world.unwind_position(position), "NotOpen");
}

#[test]
fn refuses_a_closed_position() {
    let (mut world, position) = opened();
    close_test_position(&mut world, position);
    let grace_end = world.grace_end(position);
    world.set_now(grace_end);
    assert_fails_with(world.unwind_position(position), "NotOpen");
}

#[test]
fn allowed_while_halted_or_paused() {
    let (mut world, position) = after_grace();
    world.set_market_status(MarketStatus::Halted);
    world.set_paused(true);
    unwind_test_position(&mut world, position);
}

#[test]
fn refuses_another_traders_margin() {
    let (mut world, position) = after_grace();
    let other = new_funded_trader(&mut world.ctx);
    init_test_trader_margin(&mut world.ctx, &other, world.market, world.mint)
        .expect("init_trader_margin failed");

    let mut accounts = world.unwind_position_accounts(position);
    accounts.trader_margin = trader_margin_addresses(
        &world.ctx.program_id,
        &world.market,
        &other.pubkey(),
        &world.mint,
    )
    .trader_margin;
    let instruction = unwind_position_instruction(world.ctx.program_id, accounts);
    assert_fails_with(world.send_instruction(instruction, &[]), "ConstraintSeeds");
}

#[test]
fn refuses_a_position_from_another_market() {
    let (mut world, position) = after_grace();
    let mut params = PositionMarketParams::worked_example().market;
    params.tenor_months = 6;
    let operator = world.operator.insecure_clone();
    create_test_market(&mut world.ctx, &operator, &world.mint, &params)
        .expect("create_market failed");
    let other = market_addresses(
        &world.ctx.program_id,
        &operator.pubkey(),
        &world.mint,
        &params,
    );
    let trader = world.trader.insecure_clone();
    init_test_trader_margin(&mut world.ctx, &trader, other.market, world.mint)
        .expect("init_trader_margin failed");

    let mut accounts = world.unwind_position_accounts(position);
    accounts.market = other.market;
    accounts.reserve = other.reserve;
    accounts.trader_margin = trader_margin_addresses(
        &world.ctx.program_id,
        &other.market,
        &trader.pubkey(),
        &world.mint,
    )
    .trader_margin;
    let instruction = unwind_position_instruction(world.ctx.program_id, accounts);
    assert_fails_with(world.send_instruction(instruction, &[]), "ConstraintHasOne");
}

#[test]
fn unwinds_one_of_two_positions() {
    let mut world = world();
    let first = open_test_position(&mut world, Side::PayFixed, N);
    let second = open_test_position(&mut world, Side::ReceiveFixed, 2 * N);
    let grace_end = world.grace_end(first);
    world.set_now(grace_end);
    unwind_test_position(&mut world, first);

    let snapshot = world.snapshot();
    assert_eq!(snapshot.margin_locked, 2 * LOCK);
    assert_eq!(snapshot.open_positions, 1);
    assert_eq!(snapshot.reserve_committed, 2 * LOCK);
    assert_eq!(snapshot.open_interest, 2 * N);
    let open: Position = world.ctx.fetch(&second);
    assert_eq!(open.status, PositionStatus::Open);
}

#[test]
fn late_fixing_does_not_reopen() {
    let (mut world, position) = after_grace();
    unwind_test_position(&mut world, position);

    world
        .publish_fixing(position, FIXING_RATE)
        .expect("publish_fixing failed");
    let unwound: Position = world.ctx.fetch(&position);
    assert_eq!(unwound.status, PositionStatus::Unwound);
    assert_eq!(unwound.settled_amount, 0);
}
