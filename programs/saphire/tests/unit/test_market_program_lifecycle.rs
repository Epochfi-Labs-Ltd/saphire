use anchor_lang::prelude::*;
use solana_keypair::Keypair;
use solana_signer::Signer;

use saphire::state::{Config, Market, MarketStatus};

use crate::fixtures::TestContext;

use crate::fixtures::lifecycle::{
    assert_error, create_lifecycle_config, halt_market_ix, install_market, install_operator,
    pause_program_ix, resume_market_ix, resume_program_ix,
};

// ==================================================
// HALT MARKET TESTS
// ==================================================

#[test]
fn test_halt_market_success() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), true);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Active);

    let ix = halt_market_ix(
        &ctx.program_id,
        &operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    ctx.send(&[ix], &[&operator])
        .expect("Market halt should succeed");

    let market: Market = ctx.fetch(&market_pda);

    assert!(
        matches!(market.status, MarketStatus::Halted),
        "Market should be halted"
    );
}

#[test]
fn test_halt_already_halted_market_fails() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), true);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Halted);

    let ix = halt_market_ix(
        &ctx.program_id,
        &operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    let err = ctx
        .send(&[ix], &[&operator])
        .expect_err("Already halted market should not be halted again");

    assert_error(&err, &err.meta.logs, "MarketNotActive");

    let market: Market = ctx.fetch(&market_pda);

    assert!(matches!(market.status, MarketStatus::Halted));
}

#[test]
fn test_halt_market_inactive_operator_fails() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), false);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Active);

    let ix = halt_market_ix(
        &ctx.program_id,
        &operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    let err = ctx
        .send(&[ix], &[&operator])
        .expect_err("Inactive operator should not halt market");

    assert_error(&err, &err.meta.logs, "OperatorInactive");

    let market: Market = ctx.fetch(&market_pda);

    assert!(matches!(market.status, MarketStatus::Active));
}

#[test]
fn test_halt_market_wrong_operator_fails() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();
    let wrong_operator = Keypair::new();

    // PDA belongs to the actual operator.
    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), true);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Active);

    // Supply a different operator but retain the original PDA.
    let ix = halt_market_ix(
        &ctx.program_id,
        &wrong_operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    let err = ctx
        .send(&[ix], &[&wrong_operator])
        .expect_err("Wrong operator should fail PDA validation");

    assert_error(&err, &err.meta.logs, "ConstraintSeeds");

    let market: Market = ctx.fetch(&market_pda);

    assert!(matches!(market.status, MarketStatus::Active));
}

// ==================================================
// RESUME MARKET TESTS
// ==================================================

#[test]
fn test_resume_market_success() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), true);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Halted);

    let ix = resume_market_ix(
        &ctx.program_id,
        &operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    ctx.send(&[ix], &[&operator])
        .expect("Market resume should succeed");

    let market: Market = ctx.fetch(&market_pda);

    assert!(
        matches!(market.status, MarketStatus::Active),
        "Market should be active"
    );
}

#[test]
fn test_resume_already_active_market_fails() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), true);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Active);

    let ix = resume_market_ix(
        &ctx.program_id,
        &operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    let err = ctx
        .send(&[ix], &[&operator])
        .expect_err("Active market should not be resumed again");

    assert_error(&err, &err.meta.logs, "MarketNotHalted");

    let market: Market = ctx.fetch(&market_pda);

    assert!(matches!(market.status, MarketStatus::Active));
}

#[test]
fn test_resume_market_inactive_operator_fails() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), false);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Halted);

    let ix = resume_market_ix(
        &ctx.program_id,
        &operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    let err = ctx
        .send(&[ix], &[&operator])
        .expect_err("Inactive operator should not resume market");

    assert_error(&err, &err.meta.logs, "OperatorInactive");

    let market: Market = ctx.fetch(&market_pda);

    assert!(matches!(market.status, MarketStatus::Halted));
}

#[test]
fn test_resume_market_wrong_operator_fails() {
    let mut ctx = TestContext::new();

    let operator = Keypair::new();
    let wrong_operator = Keypair::new();

    let operator_pda = install_operator(&mut ctx, &operator.pubkey(), true);

    let market_pda = install_market(&mut ctx, &operator.pubkey(), MarketStatus::Halted);

    let ix = resume_market_ix(
        &ctx.program_id,
        &wrong_operator.pubkey(),
        &operator_pda,
        &market_pda,
    );

    let err = ctx
        .send(&[ix], &[&wrong_operator])
        .expect_err("Wrong operator should fail PDA validation");

    assert_error(&err, &err.meta.logs, "ConstraintSeeds");

    let market: Market = ctx.fetch(&market_pda);

    assert!(matches!(market.status, MarketStatus::Halted));
}

// ==================================================
// PAUSE PROGRAM TESTS
// ==================================================

#[test]
fn test_pause_program_success() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();

    let config_pda = create_lifecycle_config(&mut ctx, &admin.pubkey(), false);

    let ix = pause_program_ix(&ctx.program_id, &admin.pubkey(), &config_pda);

    ctx.send(&[ix], &[&admin])
        .expect("Program pause should succeed");

    let config: Config = ctx.fetch(&config_pda);

    assert!(config.paused, "Program should be paused");

    assert_eq!(config.authority, admin.pubkey());
}

#[test]
fn test_pause_already_paused_program_fails() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();

    let config_pda = create_lifecycle_config(&mut ctx, &admin.pubkey(), true);

    let ix = pause_program_ix(&ctx.program_id, &admin.pubkey(), &config_pda);

    let err = ctx
        .send(&[ix], &[&admin])
        .expect_err("Already paused program should not be paused again");

    assert_error(&err, &err.meta.logs, "ProgramAlreadyPaused");

    let config: Config = ctx.fetch(&config_pda);

    assert!(config.paused);
}

#[test]
fn test_pause_program_unauthorized_admin_fails() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let unauthorized_admin = Keypair::new();

    let config_pda = create_lifecycle_config(&mut ctx, &admin.pubkey(), false);

    let ix = pause_program_ix(&ctx.program_id, &unauthorized_admin.pubkey(), &config_pda);

    let err = ctx
        .send(&[ix], &[&unauthorized_admin])
        .expect_err("Unauthorized admin should not pause program");

    assert_error(&err, &err.meta.logs, "UnauthorizedAdmin");

    let config: Config = ctx.fetch(&config_pda);

    assert!(!config.paused);
}

// ==================================================
// RESUME PROGRAM TESTS
// ==================================================

#[test]
fn test_resume_program_success() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();

    let config_pda = create_lifecycle_config(&mut ctx, &admin.pubkey(), true);

    let ix = resume_program_ix(&ctx.program_id, &admin.pubkey(), &config_pda);

    ctx.send(&[ix], &[&admin])
        .expect("Program resume should succeed");

    let config: Config = ctx.fetch(&config_pda);

    assert!(!config.paused, "Program should be active");

    assert_eq!(config.authority, admin.pubkey());
}

#[test]
fn test_resume_already_active_program_fails() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();

    let config_pda = create_lifecycle_config(&mut ctx, &admin.pubkey(), false);

    let ix = resume_program_ix(&ctx.program_id, &admin.pubkey(), &config_pda);

    let err = ctx
        .send(&[ix], &[&admin])
        .expect_err("Active program should not be resumed again");

    assert_error(&err, &err.meta.logs, "ProgramIsActivate");

    let config: Config = ctx.fetch(&config_pda);

    assert!(!config.paused);
}

#[test]
fn test_resume_program_unauthorized_admin_fails() {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let unauthorized_admin = Keypair::new();

    let config_pda = create_lifecycle_config(&mut ctx, &admin.pubkey(), true);

    let ix = resume_program_ix(&ctx.program_id, &unauthorized_admin.pubkey(), &config_pda);

    let err = ctx
        .send(&[ix], &[&unauthorized_admin])
        .expect_err("Unauthorized admin should not resume program");

    assert_error(&err, &err.meta.logs, "UnauthorizedAdmin");

    let config: Config = ctx.fetch(&config_pda);

    assert!(config.paused);
}
