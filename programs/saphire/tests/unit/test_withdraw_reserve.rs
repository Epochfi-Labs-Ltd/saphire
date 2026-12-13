use {
    crate::fixtures::{
        create_test_mint, deactivate_operator_instruction, fund_token_account, operator_pda,
        register_operator_instruction, send_fund_reserve, send_withdraw_reserve,
        set_reserve_committed, setup_test_reserve, token_balance, withdraw_reserve_instruction,
        ReserveInstructionArgs, ReserveSetup, TestContext,
    },
    saphire::state::Reserve,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

const INITIAL_RESERVE_FUNDING: u64 = 2_000_000_000; // 2,000 USDC
const WITHDRAW_AMOUNT: u64 = 750_000_000; // 750 USDC

/// Creates a registered operator, market, and reserve funded with USDC.
fn setup_funded_reserve() -> (TestContext, ReserveSetup) {
    let mut ctx = TestContext::new();

    // Give the operator enough USDC to fund the reserve.
    let setup = setup_test_reserve(&mut ctx, 5_000_000_000);

    let result = send_fund_reserve(&mut ctx, &setup, INITIAL_RESERVE_FUNDING);

    assert!(
        result.is_ok(),
        "Initial reserve funding failed: {:?}",
        result.err()
    );

    (ctx, setup)
}

#[test]
fn test_withdraw_reserve_success() {
    let (mut ctx, setup) = setup_funded_reserve();

    let operator_before = token_balance(&ctx, &setup.operator_ata);
    let vault_before = token_balance(&ctx, &setup.reserve_vault);

    let result = send_withdraw_reserve(&mut ctx, &setup, WITHDRAW_AMOUNT);

    assert!(
        result.is_ok(),
        "Withdraw reserve failed: {:?}",
        result.err()
    );

    let operator_after = token_balance(&ctx, &setup.operator_ata);
    let vault_after = token_balance(&ctx, &setup.reserve_vault);

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(operator_after, operator_before + WITHDRAW_AMOUNT);

    assert_eq!(vault_after, vault_before - WITHDRAW_AMOUNT);

    assert_eq!(reserve.balance, INITIAL_RESERVE_FUNDING - WITHDRAW_AMOUNT);

    // No amount was committed, so the committed amount remains unchanged.
    assert_eq!(reserve.committed, 0);
}

#[test]
fn test_withdraw_reserve_zero_amount_fails() {
    let (mut ctx, setup) = setup_funded_reserve();

    let operator_before = token_balance(&ctx, &setup.operator_ata);
    let vault_before = token_balance(&ctx, &setup.reserve_vault);

    let result = send_withdraw_reserve(&mut ctx, &setup, 0);

    crate::fixtures::assert_fails_with(result, "InvalidParams");

    assert_eq!(token_balance(&ctx, &setup.operator_ata), operator_before);

    assert_eq!(token_balance(&ctx, &setup.reserve_vault), vault_before);

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, INITIAL_RESERVE_FUNDING);
}

#[test]
fn test_withdraw_reserve_insufficient_vault_balance_fails() {
    // Only fund the reserve with 500 USDC.
    let mut ctx = TestContext::new();
    let setup = setup_test_reserve(&mut ctx, 2_000_000_000);

    const SMALL_FUNDING: u64 = 500_000_000;

    let funding_result = send_fund_reserve(&mut ctx, &setup, SMALL_FUNDING);

    assert!(funding_result.is_ok());

    // Try withdrawing 750 USDC when the vault contains only 500 USDC.
    let result = send_withdraw_reserve(&mut ctx, &setup, WITHDRAW_AMOUNT);

    crate::fixtures::assert_fails_with(result, "InsufficientWithdrawable");

    assert_eq!(token_balance(&ctx, &setup.reserve_vault), SMALL_FUNDING);

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, SMALL_FUNDING);
}

#[test]
fn test_withdraw_reserve_exceeds_uncommitted_balance_fails() {
    let (mut ctx, setup) = setup_funded_reserve();

    // Reserve balance = 2,000 USDC.
    // Committed amount = 1,500 USDC.
    // Withdrawable amount = 500 USDC.
    set_reserve_committed(&mut ctx, &setup.reserve, 1_500_000_000);

    // Attempt to withdraw 750 USDC.
    // The vault has enough tokens, but only 500 USDC is withdrawable.
    let result = send_withdraw_reserve(&mut ctx, &setup, WITHDRAW_AMOUNT);

    crate::fixtures::assert_fails_with(result, "InsufficientWithdrawable");

    assert_eq!(
        token_balance(&ctx, &setup.reserve_vault),
        INITIAL_RESERVE_FUNDING
    );

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, INITIAL_RESERVE_FUNDING);
    assert_eq!(reserve.committed, 1_500_000_000);
}

#[test]
fn test_withdraw_reserve_exact_uncommitted_balance_succeeds() {
    let (mut ctx, setup) = setup_funded_reserve();

    // 2,000 USDC balance - 1,500 USDC committed = 500 USDC withdrawable.
    set_reserve_committed(&mut ctx, &setup.reserve, 1_500_000_000);

    const EXACT_WITHDRAWABLE: u64 = 500_000_000;

    let result = send_withdraw_reserve(&mut ctx, &setup, EXACT_WITHDRAWABLE);

    assert!(
        result.is_ok(),
        "Withdrawing exact uncommitted amount failed: {:?}",
        result.err()
    );

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, 1_500_000_000);
    assert_eq!(reserve.committed, 1_500_000_000);

    assert_eq!(token_balance(&ctx, &setup.reserve_vault), 1_500_000_000);
}

#[test]
fn test_withdraw_reserve_inactive_operator_fails() {
    let (mut ctx, setup) = setup_funded_reserve();

    // Deactivate the operator using the actual instruction.
    let deactivate_ix = deactivate_operator_instruction(
        &ctx,
        &setup.admin.pubkey(),
        &setup.operator.pubkey(),
        &setup.operator_pda,
        &setup.config,
    );

    let deactivate_result = ctx.send(&[deactivate_ix], &[&setup.admin]);

    assert!(
        deactivate_result.is_ok(),
        "Operator deactivation failed: {:?}",
        deactivate_result.err()
    );

    let vault_before = token_balance(&ctx, &setup.reserve_vault);
    let operator_before = token_balance(&ctx, &setup.operator_ata);

    let result = send_withdraw_reserve(&mut ctx, &setup, WITHDRAW_AMOUNT);

    crate::fixtures::assert_fails_with(result, "OperatorInactive");

    assert_eq!(token_balance(&ctx, &setup.reserve_vault), vault_before);

    assert_eq!(token_balance(&ctx, &setup.operator_ata), operator_before);

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, INITIAL_RESERVE_FUNDING);
}

#[test]
fn test_withdraw_reserve_missing_operator_signature_fails() {
    let (mut ctx, setup) = setup_funded_reserve();

    let mut ix = withdraw_reserve_instruction(ReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: setup.operator.pubkey(),
        operator_pda: setup.operator_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: setup.mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: setup.operator_ata,
        amount: WITHDRAW_AMOUNT,
    });

    // Operator is the first account in WithdrawReserve.
    // Remove its signer privilege so the transaction can be submitted
    // with only the payer signature.
    ix.accounts[0].is_signer = false;

    let result = ctx.send(&[ix], &[]);

    assert!(
        result.is_err(),
        "Withdrawal should fail without operator signer privilege"
    );

    assert_eq!(
        token_balance(&ctx, &setup.reserve_vault),
        INITIAL_RESERVE_FUNDING
    );

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, INITIAL_RESERVE_FUNDING);
}

#[test]
fn test_withdraw_reserve_wrong_mint_fails() {
    let (mut ctx, setup) = setup_funded_reserve();

    // A mint other than market.settlement_mint must fail.
    let wrong_mint = create_test_mint(&mut ctx);

    let ix = withdraw_reserve_instruction(ReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: setup.operator.pubkey(),
        operator_pda: setup.operator_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: wrong_mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: setup.operator_ata,
        amount: WITHDRAW_AMOUNT,
    });

    let result = ctx.send(&[ix], &[&setup.operator]);

    crate::fixtures::assert_fails_with(result, "WrongMint");

    assert_eq!(
        token_balance(&ctx, &setup.reserve_vault),
        INITIAL_RESERVE_FUNDING
    );

    let reserve: Reserve = ctx.fetch(&setup.reserve);

    assert_eq!(reserve.balance, INITIAL_RESERVE_FUNDING);
}

#[test]
fn test_withdraw_reserve_other_operator_fails() {
    let (mut ctx, setup) = setup_funded_reserve();

    let intruder = Keypair::new();
    ctx.svm.airdrop(&intruder.pubkey(), 1_000_000_000).unwrap();
    let (intruder_pda, _) = operator_pda(&ctx.program_id, &intruder.pubkey());
    let register_ix = register_operator_instruction(
        &ctx,
        &setup.admin.pubkey(),
        &intruder.pubkey(),
        &setup.config,
        &intruder_pda,
    );
    ctx.send(&[register_ix], &[&setup.admin, &intruder])
        .expect("register intruder");
    let intruder_ata = fund_token_account(&mut ctx, &setup.mint, &intruder.pubkey(), 0);

    let ix = withdraw_reserve_instruction(ReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: intruder.pubkey(),
        operator_pda: intruder_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: setup.mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: intruder_ata,
        amount: WITHDRAW_AMOUNT,
    });

    let result = ctx.send(&[ix], &[&intruder]);

    crate::fixtures::assert_fails_with(result, "NotOperator");
    assert_eq!(
        token_balance(&ctx, &setup.reserve_vault),
        INITIAL_RESERVE_FUNDING
    );
}
