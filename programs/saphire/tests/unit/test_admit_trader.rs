
use crate::fixtures::*;

use anchor_lang::prelude::Pubkey;
use saphire::state::Trader;
use solana_keypair::Keypair;
use solana_signer::Signer;

// ------------------------------------------------------------
// Shared test setup
// ------------------------------------------------------------

fn setup_admit_trader() -> (TestContext, ReserveSetup, Pubkey, Pubkey, u8) {
    let mut ctx = TestContext::new();

    // Creates:
    // - Active operator
    // - Operator PDA
    // - Settlement mint
    // - Market
    // - Reserve and associated token accounts
    let setup = setup_test_reserve(&mut ctx, 0);

    // Trader does not need to be an existing on-chain account.
    let trader = Pubkey::new_unique();

    let (eligibility, bump) = eligibility_pda(
        &ctx.program_id,
        &setup.market,
        &trader,
    );

    (ctx, setup, trader, eligibility, bump)
}

// ------------------------------------------------------------
// Shared transaction helper
// ------------------------------------------------------------

fn send_admit_trader(
    ctx: &mut TestContext,
    operator: &Keypair,
    operator_pda: &Pubkey,
    trader: &Pubkey,
    settlement_mint: &Pubkey,
    market: &Pubkey,
    eligibility: &Pubkey,
) -> litesvm::types::TransactionResult {
    let ix = admit_trader_instruction(
        ctx,
        &operator.pubkey(),
        operator_pda,
        trader,
        settlement_mint,
        market,
        eligibility,
    );

    // TestContext automatically signs with its payer.
    // The operator must additionally sign this instruction.
    ctx.send(&[ix], &[operator])
}

// ------------------------------------------------------------
// 1. Successful admission
// ------------------------------------------------------------

#[test]
fn test_admit_trader_success() {
    let (mut ctx, setup, trader, eligibility, expected_bump) =
        setup_admit_trader();

    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert!(
        result.is_ok(),
        "Admitting a trader should succeed"
    );

    let trader_account: Trader = ctx.fetch(&eligibility);

    assert!(
        trader_account.is_allowed,
        "Trader should be marked as allowed"
    );

    assert_eq!(
        trader_account.bump,
        expected_bump,
        "Eligibility account should store the correct PDA bump"
    );
}

// ------------------------------------------------------------
// 2. Trader account does not need to exist beforehand
// ------------------------------------------------------------

#[test]
fn test_admit_trader_nonexistent_trader_account_succeeds() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    // The trader is just a public key.
    // It is not created or funded as an on-chain account.
    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert!(
        result.is_ok(),
        "Admission should not require the trader to have an on-chain account"
    );

    let trader_account: Trader = ctx.fetch(&eligibility);

    assert!(trader_account.is_allowed);
}

// ------------------------------------------------------------
// 3. Re-admitting an already admitted trader
// ------------------------------------------------------------

#[test]
fn test_admit_trader_already_admitted_is_idempotent() {
    let (mut ctx, setup, trader, eligibility, expected_bump) =
        setup_admit_trader();

    // First admission.
    let first_result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert!(
        first_result.is_ok(),
        "First admission should succeed"
    );

    let first_account: Trader = ctx.fetch(&eligibility);

    assert!(first_account.is_allowed);
    assert_eq!(first_account.bump, expected_bump);

    // Second admission.
    let second_result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert!(
        second_result.is_ok(),
        "Re-admitting an already admitted trader should succeed"
    );

    let second_account: Trader = ctx.fetch(&eligibility);

    assert!(second_account.is_allowed);
    assert_eq!(second_account.bump, expected_bump);
}

// ------------------------------------------------------------
// 4. Different traders must have different eligibility PDAs
// ------------------------------------------------------------

#[test]
fn test_admit_trader_different_traders_have_different_pdas() {
    let (mut ctx, setup, trader_one, eligibility_one, _) =
        setup_admit_trader();

    let trader_two = Pubkey::new_unique();

    let (eligibility_two, _) = eligibility_pda(
        &ctx.program_id,
        &setup.market,
        &trader_two,
    );

    assert_ne!(
        eligibility_one,
        eligibility_two,
        "Different traders must have different eligibility PDAs"
    );

    let first_result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader_one,
        &setup.mint,
        &setup.market,
        &eligibility_one,
    );

    assert!(first_result.is_ok());

    let second_result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader_two,
        &setup.mint,
        &setup.market,
        &eligibility_two,
    );

    assert!(second_result.is_ok());

    let first_account: Trader = ctx.fetch(&eligibility_one);
    let second_account: Trader = ctx.fetch(&eligibility_two);

    assert!(first_account.is_allowed);
    assert!(second_account.is_allowed);
}

// ------------------------------------------------------------
// 5. Inactive operator cannot admit a trader
// ------------------------------------------------------------

#[test]
fn test_admit_trader_inactive_operator_fails() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    // Deactivate the operator first.
    let deactivate_ix = deactivate_operator_instruction(
        &ctx,
        &setup.admin.pubkey(),
        &setup.operator.pubkey(),
        &setup.operator_pda,
        &setup.config,
    );

    // The payer is already signed by TestContext.
    // Admin is the additional signer for deactivation.
    let deactivate_result = ctx.send(
        &[deactivate_ix],
        &[&setup.admin],
    );

    assert!(
        deactivate_result.is_ok(),
        "Operator deactivation should succeed"
    );

    // Now try admitting a trader using the inactive operator.
    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert_fails_with(result, "OperatorInactive");
}

// ------------------------------------------------------------
// 6. Unregistered operator cannot admit a trader
// ------------------------------------------------------------

#[test]
fn test_admit_trader_unregistered_operator_fails() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    let unregistered_operator = Keypair::new();

    // The operator is also the payer for init_if_needed.
    // Fund it so the transaction can reach the handler.
    ctx.svm
        .airdrop(
            &unregistered_operator.pubkey(),
            10_000_000_000,
        )
        .unwrap();

    // Derive the correct PDA for this unregistered operator.
    // The address is valid, but the account has not been initialized.
    let (unregistered_operator_pda, _) =
        Pubkey::find_program_address(
            &[
                b"operator",
                unregistered_operator.pubkey().as_ref(),
            ],
            &ctx.program_id,
        );

    let result = send_admit_trader(
        &mut ctx,
        &unregistered_operator,
        &unregistered_operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert_fails_with(result, "OperatorNotRegistered");
}

// ------------------------------------------------------------
// 7. Invalid operator PDA fails the seeds constraint
// ------------------------------------------------------------

#[test]
fn test_admit_trader_invalid_operator_pda_fails() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    let invalid_operator_pda = Pubkey::new_unique();

    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &invalid_operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    assert_fails_with(result, "ConstraintSeeds");
}

// ------------------------------------------------------------
// 8. Missing operator signature fails
// ------------------------------------------------------------

#[test]
fn test_admit_trader_missing_operator_signature_fails() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    let mut ix = admit_trader_instruction(
        &ctx,
        &setup.operator.pubkey(),
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &eligibility,
    );

    // The first account is operator.
    // Remove its signer requirement from the transaction message.
    // Anchor's Signer<'info> validation must reject it.
    ix.accounts[0].is_signer = false;

    // Do not pass the operator as an extra signer.
    let result = ctx.send(&[ix], &[]);

    assert_fails_with(result, "ConstraintSigner");
}

// ------------------------------------------------------------
// 9. Invalid eligibility PDA fails the seeds constraint
// ------------------------------------------------------------

#[test]
fn test_admit_trader_invalid_eligibility_pda_fails() {
    let (mut ctx, setup, trader, _eligibility, _) =
        setup_admit_trader();

    let invalid_eligibility = Pubkey::new_unique();

    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &setup.market,
        &invalid_eligibility,
    );

    assert_fails_with(result, "ConstraintSeeds");
}

// ------------------------------------------------------------
// 10. Wrong settlement mint fails market PDA validation
// ------------------------------------------------------------

#[test]
fn test_admit_trader_wrong_settlement_mint_fails() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    // Create another valid SPL Token mint.
    let wrong_mint = create_test_mint(&mut ctx);

    // The market PDA was derived using setup.mint.
    // Passing a different mint must fail the market seeds constraint.
    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &wrong_mint,
        &setup.market,
        &eligibility,
    );

    assert_fails_with(result, "ConstraintSeeds");
}

// ------------------------------------------------------------
// 11. Nonexistent market account fails
// ------------------------------------------------------------

#[test]
fn test_admit_trader_nonexistent_market_fails() {
    let (mut ctx, setup, trader, eligibility, _) =
        setup_admit_trader();

    let nonexistent_market = Pubkey::new_unique();

    let result = send_admit_trader(
        &mut ctx,
        &setup.operator,
        &setup.operator_pda,
        &trader,
        &setup.mint,
        &nonexistent_market,
        &eligibility,
    );

    assert!(
        result.is_err(),
        "Admission with a nonexistent market must fail"
    );
}
