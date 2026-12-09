use crate::fixtures::{
    create_config, deactivate_operator_instruction, operator::assert_error, operator_pda,
    register_operator_instruction, TestContext,
};
use anchor_lang::prelude::*;
use saphire::{self, state::OperatorData};
use solana_keypair::Keypair;
use solana_signer::Signer;

#[test]
fn test_register_operator_success() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let operator = Keypair::new();

    // Operator pays for its PDA initialization.
    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    let config = create_config(&mut ctx, admin.pubkey());

    let (operator_pda, expected_bump) = operator_pda(&ctx.program_id, &operator.pubkey());

    let ix = register_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    let result = ctx.send(&[ix], &[&admin, &operator]);

    assert!(result.is_ok(), "Registration failed: {:?}", result.err());

    // Fetch the newly initialized PDA.
    let operator_data: OperatorData = ctx.fetch(&operator_pda);

    assert!(operator_data.active);

    assert_eq!(operator_data.operator, operator.pubkey());

    assert_eq!(operator_data.bump, expected_bump);
}

#[test]
fn test_register_operator_invalid_admin() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let unauthorized_admin = Keypair::new();
    let operator = Keypair::new();

    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    // Config belongs to the actual admin.
    let config = create_config(&mut ctx, admin.pubkey());

    let (operator_pda, _) = operator_pda(&ctx.program_id, &operator.pubkey());

    let ix = register_operator_instruction(
        &ctx,
        &unauthorized_admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    let err = ctx
        .send(&[ix], &[&unauthorized_admin, &operator])
        .expect_err("Unauthorized admin should not register operator");

    assert_error(&err, &err.meta.logs, "InvalidAdminKey");
}

#[test]
fn test_deactivate_operator_success() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let operator = Keypair::new();

    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    let config = create_config(&mut ctx, admin.pubkey());

    let (operator_pda, _) = operator_pda(&ctx.program_id, &operator.pubkey());

    // Step 1: Register operator.
    let register_ix = register_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    ctx.send(&[register_ix], &[&admin, &operator])
        .expect("Operator registration failed");

    // Verify initial state.
    let before: OperatorData = ctx.fetch(&operator_pda);

    assert!(before.active);

    // Step 2: Deactivate operator.
    let deactivate_ix = deactivate_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &operator_pda,
        &config,
    );

    let result = ctx.send(&[deactivate_ix], &[&admin]);

    assert!(result.is_ok(), "Deactivation failed: {:?}", result.err());

    // Step 3: Verify updated state.
    let after: OperatorData = ctx.fetch(&operator_pda);

    assert!(!after.active);

    // Other account fields should remain unchanged.
    assert_eq!(after.operator, operator.pubkey());

    assert_eq!(after.bump, before.bump);
}

#[test]
fn test_deactivate_operator_invalid_admin() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let unauthorized_admin = Keypair::new();
    let operator = Keypair::new();

    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    let config = create_config(&mut ctx, admin.pubkey());

    let (operator_pda, _) = operator_pda(&ctx.program_id, &operator.pubkey());

    // Register using the correct admin.
    let register_ix = register_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    ctx.send(&[register_ix], &[&admin, &operator])
        .expect("Registration failed");

    // Attempt deactivation using unauthorized admin.
    let deactivate_ix = deactivate_operator_instruction(
        &ctx,
        &unauthorized_admin.pubkey(),
        &operator.pubkey(),
        &operator_pda,
        &config,
    );

    let err = ctx
        .send(&[deactivate_ix], &[&unauthorized_admin])
        .expect_err("Unauthorized admin should not deactivate operator");

    assert_error(&err, &err.meta.logs, "InvalidAdminKey");

    // Verify operator remains active.
    let operator_data: OperatorData = ctx.fetch(&operator_pda);

    assert!(operator_data.active);
}

#[test]
fn test_deactivate_operator_wrong_operator() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let operator = Keypair::new();

    let wrong_operator = Pubkey::new_unique();

    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    let config = create_config(&mut ctx, admin.pubkey());

    let (operator_pda, _) = operator_pda(&ctx.program_id, &operator.pubkey());

    // Register the actual operator.
    let register_ix = register_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    ctx.send(&[register_ix], &[&admin, &operator])
        .expect("Registration failed");

    // Pass a different operator alongside the original PDA.
    let deactivate_ix = deactivate_operator_instruction(
        &ctx,
        &admin.pubkey(),
        &wrong_operator,
        &operator_pda,
        &config,
    );

    let err = ctx
        .send(&[deactivate_ix], &[&admin])
        .expect_err("Wrong operator should fail account validation");

    // The PDA seeds no longer match the supplied operator.
    assert!(
        !err.meta.logs.is_empty(),
        "Expected account validation logs"
    );

    // Original operator must remain active.
    let operator_data: OperatorData = ctx.fetch(&operator_pda);

    assert!(operator_data.active);
}
