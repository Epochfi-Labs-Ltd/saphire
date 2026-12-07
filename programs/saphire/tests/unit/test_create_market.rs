use anchor_lang::prelude::*;
use solana_keypair::Keypair;
use solana_signer::Signer;

use saphire::state::{Market, MarketStatus, Reserve};

use crate::fixtures::{
    create_config, create_market_instruction, create_test_mint, market_addresses, operator_pda,
    register_operator_instruction, CreateMarketParams, TestContext,
};

fn setup_market_test() -> (TestContext, Keypair, Pubkey, CreateMarketParams) {
    let mut ctx = TestContext::new();

    let settlement_mint = create_test_mint(&mut ctx);

    let admin = Keypair::new();
    let operator = Keypair::new();

    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    let config = create_config(&mut ctx, admin.pubkey());

    let (operator_pda, _) = operator_pda(&ctx.program_id, &operator.pubkey());

    let ix = register_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    let _ = ctx.send(&[ix], &[&admin, &operator]);

    let keeper = Keypair::new().pubkey();

    let params = CreateMarketParams::new(keeper);

    (ctx, operator, settlement_mint, params)
}

#[test]
fn test_create_market_success() {
    let (mut ctx, operator, settlement_mint, params) = setup_market_test();

    let addresses = market_addresses(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let result =
        crate::fixtures::create_test_market(&mut ctx, &operator, &settlement_mint, &params);

    assert!(result.is_ok(), "Create market failed: {:?}", result.err());

    let market: Market = ctx.fetch(&addresses.market);
    let reserve: Reserve = ctx.fetch(&addresses.reserve);

    assert_eq!(market.operator, operator.pubkey());
    assert_eq!(market.keeper, params.keeper);
    assert_eq!(market.benchmark_id, params.benchmark_id);
    assert_eq!(market.settlement_mint, settlement_mint);
    assert_eq!(market.start_offset_months, params.start_offset_months);
    assert_eq!(market.tenor_months, params.tenor_months);
    assert_eq!(market.day_count_basis, params.day_count_basis);
    assert_eq!(
        market.business_day_convention,
        params.business_day_convention
    );
    assert_eq!(market.initial_margin_bps, params.initial_margin_bps);
    assert_eq!(market.operator_commit_bps, params.operator_commit_bps);
    assert_eq!(market.min_notional, params.min_notional);
    assert_eq!(market.max_notional, params.max_notional);
    assert_eq!(market.open_interest_cap, params.open_interest_cap);
    assert_eq!(market.open_interest, 0);
    assert_eq!(market.quote_validity_secs, params.quote_validity_secs);
    assert_eq!(market.fixing_grace_days, params.fixing_grace_days);
    assert_eq!(market.early_close_fee_bps, params.early_close_fee_bps);
    assert_eq!(market.max_half_spread_bps, params.max_half_spread_bps);
    assert_eq!(market.position_count, 0);
    assert_eq!(market.index_start_date, params.index_start_date);

    assert!(
        matches!(market.status, MarketStatus::Active),
        "New market should have Active status"
    );

    assert_eq!(reserve.market, addresses.market);
    assert_eq!(reserve.vault, addresses.reserve_vault);
    assert_eq!(reserve.balance, 0);
    assert_eq!(reserve.committed, 0);

    assert!(
        ctx.svm.get_account(&addresses.reserve_vault).is_some(),
        "Reserve vault was not created"
    );
}

#[test]
fn test_create_market_duplicate_fails() {
    let (mut ctx, operator, settlement_mint, params) = setup_market_test();

    let first_ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let first_result = ctx.send(&[first_ix], &[&operator]);

    assert!(first_result.is_ok(), "First market creation should succeed");

    let second_ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let second_result = ctx.send(&[second_ix], &[&operator]);

    assert!(
        second_result.is_err(),
        "Duplicate market creation should fail"
    );
}

#[test]
fn test_create_market_zero_initial_margin_fails() {
    let (mut ctx, operator, settlement_mint, mut params) = setup_market_test();

    params.initial_margin_bps = 0;

    let ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let result = ctx.send(&[ix], &[&operator]);

    assert!(result.is_err());
}

#[test]
fn test_create_market_zero_operator_commit_fails() {
    let (mut ctx, operator, settlement_mint, mut params) = setup_market_test();

    params.operator_commit_bps = 0;

    let ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let result = ctx.send(&[ix], &[&operator]);

    assert!(result.is_err());
}

#[test]
fn test_create_market_max_notional_equal_to_min_fails() {
    let (mut ctx, operator, settlement_mint, mut params) = setup_market_test();

    params.max_notional = params.min_notional;

    let ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let result = ctx.send(&[ix], &[&operator]);

    assert!(result.is_err());
}

#[test]
fn test_create_market_max_notional_less_than_min_fails() {
    let (mut ctx, operator, settlement_mint, mut params) = setup_market_test();

    params.max_notional = params.min_notional - 1;

    let ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let result = ctx.send(&[ix], &[&operator]);

    assert!(result.is_err());
}

#[test]
fn test_create_market_missing_operator_signature_fails() {
    let (mut ctx, operator, settlement_mint, params) = setup_market_test();

    let mut ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    ix.accounts[0].is_signer = false;

    let result = ctx.send(&[ix], &[]);

    assert!(
        result.is_err(),
        "Market creation should fail without operator signer privilege"
    );
}

#[test]
fn test_different_tenor_produces_different_market_pda() {
    let (mut ctx, operator, settlement_mint, params) = setup_market_test();

    let first_addresses = market_addresses(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let mut second_params = params.clone();
    second_params.tenor_months = 12;

    let second_addresses = market_addresses(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &second_params,
    );

    assert_ne!(first_addresses.market, second_addresses.market);

    let first_ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &params,
    );

    let second_ix = create_market_instruction(
        &ctx.program_id,
        &operator.pubkey(),
        &settlement_mint,
        &second_params,
    );

    let result = ctx.send(&[first_ix, second_ix], &[&operator]);

    assert!(
        result.is_ok(),
        "Both markets should be created: {:?}",
        result.err()
    );

    let first_market: Market = ctx.fetch(&first_addresses.market);
    let second_market: Market = ctx.fetch(&second_addresses.market);

    assert_eq!(first_market.tenor_months, 6);
    assert_eq!(second_market.tenor_months, 12);
}
