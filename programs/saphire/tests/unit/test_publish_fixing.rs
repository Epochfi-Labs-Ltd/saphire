use anchor_lang::{prelude::*, solana_program::instruction::Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;

use crate::fixtures::{
    fixing::{
        assert_fixing_error, fixing_addresses, install_fixing_config, install_fixing_market,
        install_fixing_operator, publish_fixing_instruction, travel_to_timestamp, FixingArgs,
        FIXING_RATE, PERIOD_END, PERIOD_START, RATE_CEILING,
    },
    TestContext,
};

use saphire::state::{Fixing, MarketStatus};

struct FixingFixture {
    ctx: TestContext,
    operator: Keypair,
    operator_pda: Pubkey,
    config: Pubkey,
    market: Pubkey,
}

impl FixingFixture {
    fn new(
        operator_active: bool,
        market_status: MarketStatus,
        program_paused: bool,
    ) -> Self {
        let mut ctx = TestContext::new();

        let admin = Keypair::new();
        let operator = Keypair::new();

        let _res = ctx.svm.airdrop(&operator.pubkey(), 5_000_000_000);

        let config = install_fixing_config(&mut ctx, &admin.pubkey(), program_paused);

        let operator_pda = install_fixing_operator(&mut ctx, &operator.pubkey(), operator_active);

        let market = install_fixing_market(&mut ctx, &operator.pubkey(), market_status);

        Self {
            ctx,
            operator,
            operator_pda,
            config,
            market,
        }
    }

    fn instruction(
        &self,
        period_start: i64,
        period_end: i64,
        rate: u64,
        source_hash: [u8; 32],
    ) -> Instruction {
        publish_fixing_instruction(FixingArgs {
            program_id: &self.ctx.program_id,
            operator: &self.operator.pubkey(),
            operator_pda: &self.operator_pda,
            config: &self.config,
            market: &self.market,
            period_start,
            period_end,
            rate,
            source_hash,
        })
    }

    fn publish(
        &mut self,
        period_start: i64,
        period_end: i64,
        rate: u64,
        source_hash: [u8; 32],
    ) -> litesvm::types::TransactionResult {
        let ix = self.instruction(period_start, period_end, rate, source_hash);

        self.ctx.send(&[ix], &[&self.operator])
    }

    fn advance_to(
        &mut self,
        timestamp: i64,
    ) {
        travel_to_timestamp(&mut self.ctx, timestamp);
    }

    fn fixing_pda(
        &self,
        period_start: i64,
        period_end: i64,
    ) -> Pubkey {
        fixing_addresses(&self.ctx.program_id, &self.market, period_start, period_end).0
    }
}

const SOURCE_HASH: [u8; 32] = [7u8; 32];

#[test]
fn test_publish_fixing_success_after_period_end() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    // Initially, the simulated chain is before the contract's end.
    let current_clock = fixture.ctx.svm.get_sysvar::<Clock>();
    assert!(current_clock.unix_timestamp < PERIOD_END);

    // Travel to the exact period end.
    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(
        result.is_ok(),
        "Publishing fixing should succeed after period end: {result:?}"
    );

    let fixing_pda = fixture.fixing_pda(PERIOD_START, PERIOD_END);

    let fixing: Fixing = fixture.ctx.fetch(&fixing_pda);

    assert_eq!(fixing.market, fixture.market);
    assert_eq!(fixing.period_start, PERIOD_START);
    assert_eq!(fixing.period_end, PERIOD_END);
    assert_eq!(fixing.rate, FIXING_RATE);
    assert_eq!(fixing.source_hash, SOURCE_HASH);
    assert!(fixing.published_at >= PERIOD_END);

    let (_, expected_bump) = fixing_addresses(
        &fixture.ctx.program_id,
        &fixture.market,
        PERIOD_START,
        PERIOD_END,
    );

    assert_eq!(fixing.bump, expected_bump);
}

#[test]
fn test_publish_fixing_fails_before_period_end() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    // Travel to one second before maturity.
    fixture.advance_to(PERIOD_END - 1);

    let result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "PeriodNotEnded");

    // The failed transaction must not leave a fixing account behind.
    let fixing_pda = fixture.fixing_pda(PERIOD_START, PERIOD_END);

    assert!(
        fixture.ctx.svm.get_account(&fixing_pda).is_none(),
        "Fixing account should not exist after a failed transaction"
    );
}

#[test]
fn test_publish_fixing_fails_with_zero_period_start() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(0, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "InvalidParams");
}

#[test]
fn test_publish_fixing_fails_when_period_start_equals_period_end() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_END, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "InvalidParams");
}

#[test]
fn test_publish_fixing_fails_when_period_start_is_after_period_end() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END + 100);

    let result = fixture.publish(PERIOD_END + 10, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "InvalidParams");
}

#[test]
fn test_publish_fixing_fails_with_zero_rate() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_START, PERIOD_END, 0, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "RateOutOfRange");
}

#[test]
fn test_publish_fixing_fails_when_rate_exceeds_ceiling() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_START, PERIOD_END, RATE_CEILING + 1, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "RateOutOfRange");
}

#[test]
fn test_publish_fixing_fails_for_inactive_operator() {
    let mut fixture = FixingFixture::new(false, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "OperatorInactive");
}

#[test]
fn test_publish_fixing_fails_when_program_is_paused() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, true);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "ProgramPaused");
}

#[test]
fn test_publish_fixing_fails_for_halted_market() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Halted, false);

    fixture.advance_to(PERIOD_END);

    let result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "MarketHalted");
}

#[test]
fn test_publish_fixing_fails_for_unauthorized_operator() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    let wrong_operator = Keypair::new();

    let _res = fixture
        .ctx
        .svm
        .airdrop(&wrong_operator.pubkey(), 5_000_000_000);

    let wrong_operator_pda =
        install_fixing_operator(&mut fixture.ctx, &wrong_operator.pubkey(), true);

    let ix = publish_fixing_instruction(FixingArgs {
        program_id: &fixture.ctx.program_id,
        operator: &wrong_operator.pubkey(),
        operator_pda: &wrong_operator_pda,
        config: &fixture.config,
        market: &fixture.market,
        period_start: PERIOD_START,
        period_end: PERIOD_END,
        rate: FIXING_RATE,
        source_hash: SOURCE_HASH,
    });

    fixture.advance_to(PERIOD_END);

    let result = fixture.ctx.send(&[ix], &[&wrong_operator]);

    assert!(result.is_err());

    let err = result.unwrap_err();
    assert_fixing_error(&err, "NotOperator");
}

#[test]
fn test_publish_fixing_fails_when_fixing_already_exists() {
    let mut fixture = FixingFixture::new(true, MarketStatus::Active, false);

    fixture.advance_to(PERIOD_END);

    let first_result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE, SOURCE_HASH);

    assert!(first_result.is_ok());

    // The same period maps to the same fixing PDA.
    // The instruction uses `init`, not `init_if_needed`,
    // so a second publication must fail.
    let second_result = fixture.publish(PERIOD_START, PERIOD_END, FIXING_RATE + 1, SOURCE_HASH);

    assert!(second_result.is_err());

    let fixing_pda = fixture.fixing_pda(PERIOD_START, PERIOD_END);

    let fixing: Fixing = fixture.ctx.fetch(&fixing_pda);

    // The original fixing must remain unchanged.
    assert_eq!(fixing.rate, FIXING_RATE);
    assert_eq!(fixing.source_hash, SOURCE_HASH);
}
