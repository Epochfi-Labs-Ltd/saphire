use {
    crate::fixtures::{
        fund_reserve_instruction, setup_test_reserve, token_balance, FundReserveInstructionArgs,
        TestContext,
    },
    saphire::state::Reserve,
    solana_signer::Signer,
};

const FUND_AMOUNT: u64 = 1_000_000_000; // 1,000 USDC (6 decimals)

#[test]
fn test_fund_reserve_success() {
    let mut ctx = TestContext::new();
    let setup = setup_test_reserve(&mut ctx, 5_000_000_000);

    let operator_balance_before = token_balance(&ctx, &setup.operator_ata);
    let reserve_balance_before = token_balance(&ctx, &setup.reserve_vault);

    let result = crate::fixtures::send_fund_reserve(&mut ctx, &setup, FUND_AMOUNT);

    assert!(result.is_ok(), "Fund reserve failed: {:?}", result.err());

    let operator_balance_after = token_balance(&ctx, &setup.operator_ata);
    let reserve_balance_after = token_balance(&ctx, &setup.reserve_vault);
    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(
        operator_balance_after,
        operator_balance_before - FUND_AMOUNT
    );
    assert_eq!(reserve_balance_after, reserve_balance_before + FUND_AMOUNT);
    assert_eq!(reserve.balance, FUND_AMOUNT);
}

#[test]
fn test_fund_reserve_zero_amount_fails() {
    let mut ctx = TestContext::new();
    let setup = setup_test_reserve(&mut ctx, 5_000_000_000);

    let operator_balance_before = token_balance(&ctx, &setup.operator_ata);
    let reserve_balance_before = token_balance(&ctx, &setup.reserve_vault);

    let result = crate::fixtures::send_fund_reserve(&mut ctx, &setup, 0);

    crate::fixtures::assert_fails_with(result, "InvalidParams");

    assert_eq!(
        token_balance(&ctx, &setup.operator_ata),
        operator_balance_before
    );
    assert_eq!(
        token_balance(&ctx, &setup.reserve_vault),
        reserve_balance_before
    );

    let reserve: Reserve = ctx.fetch(&setup.reserve);
    assert_eq!(reserve.balance, 0);
}

#[test]
fn test_fund_reserve_insufficient_balance_fails() {
    let mut ctx = TestContext::new();
    let setup = setup_test_reserve(&mut ctx, 500_000_000);

    let operator_balance_before = token_balance(&ctx, &setup.operator_ata);

    let result = crate::fixtures::send_fund_reserve(&mut ctx, &setup, FUND_AMOUNT);

    crate::fixtures::assert_fails_with(result, "InsufficientBalanceForFunding");

    assert_eq!(
        token_balance(&ctx, &setup.operator_ata),
        operator_balance_before
    );
    assert_eq!(token_balance(&ctx, &setup.reserve_vault), 0);

    let reserve: Reserve = ctx.fetch(&setup.reserve);
    assert_eq!(reserve.balance, 0);
}

#[test]
fn test_fund_reserve_missing_operator_signature_fails() {
    let mut ctx = TestContext::new();
    let setup = setup_test_reserve(&mut ctx, 5_000_000_000);

    let mut ix = fund_reserve_instruction(FundReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: setup.operator.pubkey(),
        operator_pda: setup.operator_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: setup.mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: setup.operator_ata,
        amount: FUND_AMOUNT,
    });

    // The operator is the first account in FundReserve.
    // Remove its signer privilege so the payer can sign the transaction
    // and the program itself rejects the missing operator signature.
    ix.accounts[0].is_signer = false;

    let result = ctx.send(&[ix], &[]);

    assert!(
        result.is_err(),
        "Funding should fail without operator signer privilege"
    );

    assert_eq!(token_balance(&ctx, &setup.operator_ata), 5_000_000_000);
    assert_eq!(token_balance(&ctx, &setup.reserve_vault), 0);

    let reserve: Reserve = ctx.fetch(&setup.reserve);
    assert_eq!(reserve.balance, 0);
}

#[test]
fn test_fund_reserve_wrong_mint_fails() {
    let mut ctx = TestContext::new();
    let setup = setup_test_reserve(&mut ctx, 5_000_000_000);

    // A different mint must fail the EXPECTED_MINT address constraint.
    let wrong_mint = crate::fixtures::create_test_mint(&mut ctx);

    let ix = fund_reserve_instruction(FundReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: setup.operator.pubkey(),
        operator_pda: setup.operator_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: wrong_mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: setup.operator_ata,
        amount: FUND_AMOUNT,
    });

    let result = ctx.send(&[ix], &[&setup.operator]);

    crate::fixtures::assert_fails_with(result, "InvalidParams");

    assert_eq!(token_balance(&ctx, &setup.operator_ata), 5_000_000_000);
    assert_eq!(token_balance(&ctx, &setup.reserve_vault), 0);

    let reserve: Reserve = ctx.fetch(&setup.reserve);
    assert_eq!(reserve.balance, 0);
}
