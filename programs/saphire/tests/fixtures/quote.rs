use anchor_lang::prelude::*;
use anchor_lang::{solana_program::instruction::Instruction, InstructionData, ToAccountMetas};

use saphire::{
    self,
    state::{Config, Market, MarketStatus, OperatorData},
};

use crate::fixtures::{install_anchor_account, TestContext};

// ==================================================
// CONFIG FIXTURE
// ==================================================

pub fn install_quote_config(
    ctx: &mut TestContext,
    admin: &Pubkey,
    paused: bool,
    rate_ceiling: u64,
) -> Pubkey {
    let (config_pda, bump) = Pubkey::find_program_address(&[b"config"], &ctx.program_id);

    let config = Config {
        authority: *admin,
        protocol_fee_bps: 100,
        fee_vault: Pubkey::new_unique(),
        rate_ceiling,
        paused,
        bump,
    };

    install_anchor_account(ctx, config_pda, &config, 8 + Config::INIT_SPACE);

    config_pda
}

// ==================================================
// OPERATOR FIXTURE
// ==================================================

pub fn install_quote_operator(
    ctx: &mut TestContext,
    operator: &Pubkey,
    active: bool,
) -> Pubkey {
    let (operator_pda, bump) =
        Pubkey::find_program_address(&[b"operator", operator.as_ref()], &ctx.program_id);

    let operator_data = OperatorData {
        active,
        bump,
        operator: *operator,
    };

    install_anchor_account(
        ctx,
        operator_pda,
        &operator_data,
        8 + OperatorData::INIT_SPACE,
    );

    operator_pda
}

// ==================================================
// MARKET FIXTURE
// ==================================================

pub fn install_quote_market(
    ctx: &mut TestContext,
    operator: &Pubkey,
    status: MarketStatus,
    max_half_spread_bps: u16,
) -> Pubkey {
    let benchmark_id = 1u8;
    let settlement_mint = Pubkey::new_unique();
    let start_offset_months = 3u8;
    let tenor_months = 6u8;

    let (market_pda, bump) = Pubkey::find_program_address(
        &[
            b"market",
            &benchmark_id.to_le_bytes(),
            settlement_mint.as_ref(),
            &start_offset_months.to_le_bytes(),
            &tenor_months.to_le_bytes(),
        ],
        &ctx.program_id,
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

        min_notional: 10_000,
        max_notional: 5_000_000,
        open_interest_cap: 50_000_000,
        open_interest: 0,

        quote_validity_secs: 86_400,
        fixing_grace_days: 5,
        early_close_fee_bps: 5,
        max_half_spread_bps,

        status,
        position_count: 0,
        index_start_date: 0,
        bump,
    };

    install_anchor_account(ctx, market_pda, &market, 8 + Market::INIT_SPACE);

    market_pda
}

// ==================================================
// QUOTE PDA
// ==================================================

pub fn derive_quote_pda(
    program_id: &Pubkey,
    market: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"quote", market.as_ref()], program_id)
}

// ==================================================
// PUBLISH QUOTE INSTRUCTION
// ==================================================

pub struct PublishQuoteArgs<'a> {
    pub program_id: &'a Pubkey,
    pub operator: &'a Pubkey,
    pub operator_pda: &'a Pubkey,
    pub market: &'a Pubkey,
    pub config: &'a Pubkey,
    pub quote: &'a Pubkey,
    pub fixed_mid: u64,
    pub half_spread_bps: u16,
    pub max_notional_at_quote: u64,
}

pub fn publish_quote_ix(params: PublishQuoteArgs) -> Instruction {
    Instruction::new_with_bytes(
        *params.program_id,
        &saphire::instruction::PublishQuote {
            fixed_mid: params.fixed_mid,
            half_spread_bps: params.half_spread_bps,
            max_notional_at_quote: params.max_notional_at_quote,
        }
        .data(),
        saphire::accounts::PublishQuote {
            operator: *params.operator,
            operator_pda: *params.operator_pda,
            market: *params.market,
            config: *params.config,
            quote: *params.quote,
            system_program: anchor_lang::system_program::ID,
        }
        .to_account_metas(None),
    )
}

// ==================================================
// ERROR ASSERTION
// ==================================================

pub fn assert_quote_error(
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
