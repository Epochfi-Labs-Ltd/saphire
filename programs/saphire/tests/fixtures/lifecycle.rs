use anchor_lang::prelude::*;
use anchor_lang::{solana_program::instruction::Instruction, InstructionData, ToAccountMetas};
// use solana_signer::Signer;

use saphire::{
    self,
    state::{Config, Market, MarketStatus, OperatorData},
};

use crate::fixtures::{install_anchor_account, operator_pda, TestContext};

// --------------------------------------------------
// CONFIG FIXTURE
// --------------------------------------------------

pub fn create_lifecycle_config(
    ctx: &mut TestContext,
    admin: &Pubkey,
    paused: bool,
) -> Pubkey {
    let (config_pda, bump) = Pubkey::find_program_address(&[b"config"], &ctx.program_id);

    let config = Config {
        authority: *admin,
        protocol_fee_bps: 100,
        fee_vault: Pubkey::new_unique(),
        rate_ceiling: 1_000_000,
        paused,
        bump,
    };

    install_anchor_account(ctx, config_pda, &config, 8 + Config::INIT_SPACE);

    config_pda
}

// --------------------------------------------------
// OPERATOR FIXTURE
// --------------------------------------------------

pub fn install_operator(
    ctx: &mut TestContext,
    operator: &Pubkey,
    active: bool,
) -> Pubkey {
    let (operator_pda, bump) = operator_pda(&ctx.program_id, operator);

    let data = OperatorData {
        active,
        bump,
        operator: *operator,
    };

    install_anchor_account(ctx, operator_pda, &data, 8 + OperatorData::INIT_SPACE);

    operator_pda
}

// --------------------------------------------------
// MARKET FIXTURE
// --------------------------------------------------

pub fn market_pda(
    program_id: &Pubkey,
    benchmark_id: u8,
    settlement_mint: &Pubkey,
    start_offset_months: u8,
    tenor_months: u8,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            b"market",
            &benchmark_id.to_le_bytes(),
            settlement_mint.as_ref(),
            &start_offset_months.to_le_bytes(),
            &tenor_months.to_le_bytes(),
        ],
        program_id,
    )
}

pub fn install_market(
    ctx: &mut TestContext,
    operator: &Pubkey,
    status: MarketStatus,
) -> Pubkey {
    let benchmark_id = 1u8;
    let settlement_mint = Pubkey::new_unique();
    let start_offset_months = 3u8;
    let tenor_months = 6u8;

    let (market_pda, bump) = market_pda(
        &ctx.program_id,
        benchmark_id,
        &settlement_mint,
        start_offset_months,
        tenor_months,
    );

    let market = Market {
        operator: *operator,
        keeper: Pubkey::new_unique(),
        benchmark_id,
        settlement_mint,
        start_offset_months,
        tenor_months,
        day_count_basis: 360,
        business_day_convention: 0,
        initial_margin_bps: 200,
        operator_commit_bps: 200,
        min_notional: 10_000_000_000,
        max_notional: 5_000_000_000_000,
        open_interest_cap: 50_000_000_000_000,
        open_interest: 0,
        quote_validity_secs: 86_400,
        fixing_grace_days: 5,
        early_close_fee_bps: 5,
        max_half_spread_bps: 20,
        status,
        position_count: 0,
        index_start_date: 0,
        bump,
    };

    install_anchor_account(ctx, market_pda, &market, 8 + Market::INIT_SPACE);

    market_pda
}

// --------------------------------------------------
// HALT MARKET INSTRUCTION
// --------------------------------------------------

pub fn halt_market_ix(
    program_id: &Pubkey,
    operator: &Pubkey,
    operator_pda: &Pubkey,
    market: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &saphire::instruction::HaltMarket {}.data(),
        saphire::accounts::HaltMarket {
            operator: *operator,
            operator_pda: *operator_pda,
            market: *market,
        }
        .to_account_metas(None),
    )
}

// --------------------------------------------------
// RESUME MARKET INSTRUCTION
// --------------------------------------------------

pub fn resume_market_ix(
    program_id: &Pubkey,
    operator: &Pubkey,
    operator_pda: &Pubkey,
    market: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &saphire::instruction::ResumeMarket {}.data(),
        saphire::accounts::ResumeMarket {
            operator: *operator,
            operator_pda: *operator_pda,
            market: *market,
        }
        .to_account_metas(None),
    )
}

// --------------------------------------------------
// PAUSE PROGRAM INSTRUCTION
// --------------------------------------------------

pub fn pause_program_ix(
    program_id: &Pubkey,
    admin: &Pubkey,
    config: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &saphire::instruction::PauseProgram {}.data(),
        saphire::accounts::PauseProgram {
            admin: *admin,
            config: *config,
        }
        .to_account_metas(None),
    )
}

// --------------------------------------------------
// RESUME PROGRAM INSTRUCTION
// --------------------------------------------------

pub fn resume_program_ix(
    program_id: &Pubkey,
    admin: &Pubkey,
    config: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &saphire::instruction::ResumeProgram {}.data(),
        saphire::accounts::ResumeProgram {
            admin: *admin,
            config: *config,
        }
        .to_account_metas(None),
    )
}

// --------------------------------------------------
// ERROR ASSERTION
// --------------------------------------------------

pub fn assert_error(
    err: &impl std::fmt::Debug,
    logs: &[String],
    expected: &str,
) {
    let logs = logs.join("\n");

    assert!(
        logs.contains(expected),
        "Expected error '{}', but received:\n{}\nFull error: {:#?}",
        expected,
        logs,
        err,
    );
}
