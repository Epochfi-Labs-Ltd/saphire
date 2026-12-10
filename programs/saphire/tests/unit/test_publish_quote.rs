use anchor_lang::{prelude::*, solana_program::instruction::Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;

use saphire::state::{MarketStatus, Quote};

use crate::fixtures::TestContext;

use crate::fixtures::quote::{
    assert_quote_error, derive_quote_pda, install_quote_config, install_quote_market,
    install_quote_operator, publish_quote_ix, PublishQuoteArgs,
};

// ==================================================
// SHARED TEST FIXTURE
// ==================================================

struct QuoteFixture {
    ctx: TestContext,
    operator: Keypair,
    operator_pda: Pubkey,
    market: Pubkey,
    config: Pubkey,
    quote: Pubkey,
}

fn setup_quote_test(
    operator_active: bool,
    market_status: MarketStatus,
    program_paused: bool,
    max_half_spread_bps: u16,
    rate_ceiling: u64,
) -> QuoteFixture {
    let mut ctx = TestContext::new();

    let admin = Keypair::new();
    let operator = Keypair::new();

    // Operator pays for Quote PDA initialization.
    ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000).unwrap();

    let config = install_quote_config(&mut ctx, &admin.pubkey(), program_paused, rate_ceiling);

    let operator_pda = install_quote_operator(&mut ctx, &operator.pubkey(), operator_active);

    let market = install_quote_market(
        &mut ctx,
        &operator.pubkey(),
        market_status,
        max_half_spread_bps,
    );

    let (quote, _) = derive_quote_pda(&ctx.program_id, &market);

    QuoteFixture {
        ctx,
        operator,
        operator_pda,
        market,
        config,
        quote,
    }
}

impl QuoteFixture {
    fn instruction(
        &self,
        fixed_mid: u64,
        half_spread_bps: u16,
        max_notional_at_quote: u64,
    ) -> Instruction {
        publish_quote_ix(PublishQuoteArgs {
            program_id: &self.ctx.program_id,
            operator: &self.operator.pubkey(),
            operator_pda: &self.operator_pda,
            market: &self.market,
            config: &self.config,
            quote: &self.quote,
            fixed_mid,
            half_spread_bps,
            max_notional_at_quote,
        })
    }

    fn publish_success(
        &mut self,
        fixed_mid: u64,
        half_spread_bps: u16,
        max_notional_at_quote: u64,
    ) {
        let ix = self.instruction(fixed_mid, half_spread_bps, max_notional_at_quote);

        self.ctx
            .send(&[ix], &[&self.operator])
            .expect("Quote publication failed");
    }
}

// ==================================================
// 1. SUCCESSFUL INITIAL QUOTE PUBLICATION
// ==================================================

#[test]
fn test_publish_quote_success() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    let fixed_mid = 4_050;
    let half_spread_bps = 10;
    let max_notional = 1_000_000;

    fixture.publish_success(fixed_mid, half_spread_bps, max_notional);

    let quote: Quote = fixture.ctx.fetch(&fixture.quote);

    assert_eq!(quote.market, fixture.market);
    assert_eq!(quote.fixed_mid, fixed_mid);
    assert_eq!(quote.half_spread_bps, half_spread_bps);
    assert_eq!(quote.max_notional_at_quote, max_notional);

    assert!(
        quote.published_at >= 0,
        "Published timestamp should be valid"
    );

    let (_, expected_bump) = derive_quote_pda(&fixture.ctx.program_id, &fixture.market);

    assert_eq!(quote.bump, expected_bump);
}

// ==================================================
// 2. REPUBLISH QUOTE / UPDATE EXISTING PDA
// ==================================================

#[test]
fn test_republish_quote_updates_existing_account() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    // First publication.
    fixture.publish_success(4_050, 10, 1_000_000);

    let first_quote: Quote = fixture.ctx.fetch(&fixture.quote);

    assert_eq!(first_quote.fixed_mid, 4_050);
    assert_eq!(first_quote.half_spread_bps, 10);
    assert_eq!(first_quote.max_notional_at_quote, 1_000_000);

    // Second publication updates the same PDA.
    fixture.publish_success(4_100, 15, 2_000_000);

    let updated_quote: Quote = fixture.ctx.fetch(&fixture.quote);

    assert_eq!(updated_quote.market, fixture.market);
    assert_eq!(updated_quote.fixed_mid, 4_100);
    assert_eq!(updated_quote.half_spread_bps, 15);
    assert_eq!(updated_quote.max_notional_at_quote, 2_000_000);

    assert_eq!(updated_quote.bump, first_quote.bump,);

    assert!(
        updated_quote.published_at >= first_quote.published_at,
        "Updated quote timestamp should not move backwards"
    );
}

// ==================================================
// 3. INACTIVE OPERATOR
// ==================================================

#[test]
fn test_publish_quote_inactive_operator_fails() {
    let mut fixture = setup_quote_test(false, MarketStatus::Active, false, 25, 50_000);

    let ix = fixture.instruction(4_050, 10, 1_000_000);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Inactive operator must not publish quotes");

    assert_quote_error(&err, &err.meta.logs, "OperatorInactive");
}

// ==================================================
// 4. UNAUTHORIZED OPERATOR
// ==================================================

#[test]
fn test_publish_quote_unauthorized_operator_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    let unauthorized_operator = Keypair::new();

    fixture
        .ctx
        .svm
        .airdrop(&unauthorized_operator.pubkey(), 5_000_000_000)
        .unwrap();

    let unauthorized_operator_pda =
        install_quote_operator(&mut fixture.ctx, &unauthorized_operator.pubkey(), true);

    let ix = publish_quote_ix(PublishQuoteArgs {
        program_id: &fixture.ctx.program_id,
        operator: &unauthorized_operator.pubkey(),
        operator_pda: &unauthorized_operator_pda,
        market: &fixture.market,
        config: &fixture.config,
        quote: &fixture.quote,
        fixed_mid: 4_050,
        half_spread_bps: 10,
        max_notional_at_quote: 1_000_000,
    });

    let err = fixture
        .ctx
        .send(&[ix], &[&unauthorized_operator])
        .expect_err("Unauthorized operator must not publish quote");

    assert_quote_error(&err, &err.meta.logs, "UnauthorizedAccess");
}

// ==================================================
// 5. HALTED MARKET
// ==================================================

#[test]
fn test_publish_quote_halted_market_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Halted, false, 25, 50_000);

    let ix = fixture.instruction(4_050, 10, 1_000_000);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Cannot publish quote for halted market");

    assert_quote_error(&err, &err.meta.logs, "MarketNotActive");
}

// ==================================================
// 6. PAUSED PROGRAM
// ==================================================

#[test]
fn test_publish_quote_program_paused_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, true, 25, 50_000);

    let ix = fixture.instruction(4_050, 10, 1_000_000);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Cannot publish quote while program is paused");

    assert_quote_error(&err, &err.meta.logs, "ProgramPaused");
}

// ==================================================
// 7. SPREAD TOO HIGH
// ==================================================

#[test]
fn test_publish_quote_spread_too_high_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    // Market allows a maximum of 25 bps.
    // Attempt to publish 26 bps.
    let ix = fixture.instruction(4_050, 26, 1_000_000);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Spread above market limit should fail");

    assert_quote_error(&err, &err.meta.logs, "SpreadTooHigh");
}

// ==================================================
// 8. ZERO FIXED RATE
// ==================================================

#[test]
fn test_publish_quote_zero_fixed_mid_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    let ix = fixture.instruction(0, 10, 1_000_000);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Zero fixed rate should fail");

    assert_quote_error(&err, &err.meta.logs, "RateOutOfRange");
}

// ==================================================
// 9. RATE ABOVE CONFIG CEILING
// ==================================================

#[test]
fn test_publish_quote_rate_above_ceiling_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    let ix = fixture.instruction(50_001, 10, 1_000_000);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Rate above config ceiling should fail");

    assert_quote_error(&err, &err.meta.logs, "RateOutOfRange");
}

// ==================================================
// 10. ZERO MAXIMUM NOTIONAL
// ==================================================

#[test]
fn test_publish_quote_zero_notional_fails() {
    let mut fixture = setup_quote_test(true, MarketStatus::Active, false, 25, 50_000);

    let ix = fixture.instruction(4_050, 10, 0);

    let err = fixture
        .ctx
        .send(&[ix], &[&fixture.operator])
        .expect_err("Zero maximum notional should fail");

    assert_quote_error(&err, &err.meta.logs, "InvalidNotional");
}
