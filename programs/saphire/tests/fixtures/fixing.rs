use anchor_lang::{
    prelude::*, solana_program::instruction::Instruction, InstructionData, ToAccountMetas,
};

use crate::fixtures::{install_anchor_account, TestContext};

use saphire::state::{Config, Market, MarketStatus, OperatorData};

pub const PERIOD_START: i64 = 1_800_000_000;
pub const PERIOD_END: i64 = 1_900_000_000;

pub const RATE_CEILING: u64 = 1_000_000;

pub const FIXING_RATE: u64 = 405_000;

pub fn fixing_addresses(
    program_id: &Pubkey,
    market: &Pubkey,
    period_start: i64,
    period_end: i64,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            b"fixing",
            market.as_ref(),
            &period_start.to_le_bytes(),
            &period_end.to_le_bytes(),
        ],
        program_id,
    )
}

pub fn install_fixing_config(
    ctx: &mut TestContext,
    admin: &Pubkey,
    paused: bool,
) -> Pubkey {
    let (config_pda, bump) = Pubkey::find_program_address(&[b"config"], &ctx.program_id);

    let config = Config {
        authority: *admin,
        protocol_fee_bps: 100,
        fee_vault: Pubkey::new_unique(),
        rate_ceiling: RATE_CEILING,
        paused,
        bump,
    };

    install_anchor_account(ctx, config_pda, &config, 8 + Config::INIT_SPACE);

    config_pda
}

pub fn install_fixing_operator(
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

pub fn install_fixing_market(
    ctx: &mut TestContext,
    operator: &Pubkey,
    status: MarketStatus,
) -> Pubkey {
    let benchmark_id = 1u8;
    let settlement_mint = Pubkey::new_unique();
    let start_offset_months = 3u8;
    let tenor_months = 6u8;

    let benchmark_bytes = benchmark_id.to_le_bytes();
    let start_bytes = start_offset_months.to_le_bytes();
    let tenor_bytes = tenor_months.to_le_bytes();

    let (market_pda, bump) = Pubkey::find_program_address(
        &[
            b"market",
            &benchmark_bytes,
            settlement_mint.as_ref(),
            &start_bytes,
            &tenor_bytes,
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
        business_day_convention: 1,
        initial_margin_bps: 200,
        operator_commit_bps: 200,
        min_notional: 10_000_000_000,
        max_notional: 5_000_000_000_000,
        open_interest_cap: 50_000_000_000_000,
        open_interest: 0,
        quote_validity_secs: 86_400,
        fixing_grace_days: 5,
        early_close_fee_bps: 5,
        max_half_spread_bps: 10,
        status,
        position_count: 0,
        index_start_date: 1_800_000_000,
        bump,
    };

    install_anchor_account(ctx, market_pda, &market, 8 + Market::INIT_SPACE);

    market_pda
}

pub struct FixingArgs<'a> {
    pub program_id: &'a Pubkey,
    pub operator: &'a Pubkey,
    pub operator_pda: &'a Pubkey,
    pub config: &'a Pubkey,
    pub market: &'a Pubkey,
    pub period_start: i64,
    pub period_end: i64,
    pub rate: u64,
    pub source_hash: [u8; 32],
}

pub fn publish_fixing_instruction(params: FixingArgs) -> Instruction {
    let (fixing, _) = fixing_addresses(
        params.program_id,
        params.market,
        params.period_start,
        params.period_end,
    );

    Instruction {
        program_id: *params.program_id,
        accounts: saphire::accounts::PublishFixing {
            operator: *params.operator,
            operator_pda: *params.operator_pda,
            config: *params.config,
            market: *params.market,
            fixing,
            system_program: anchor_lang::system_program::ID,
        }
        .to_account_metas(None),
        data: saphire::instruction::PublishFixing {
            period_start: params.period_start,
            period_end: params.period_end,
            rate: params.rate,
            source_hash: params.source_hash,
        }
        .data(),
    }
}

pub fn travel_to_timestamp(
    ctx: &mut TestContext,
    timestamp: i64,
) {
    let current_clock = ctx.svm.get_sysvar::<Clock>();

    ctx.svm.warp_to_slot(current_clock.slot + 1);

    let mut future_clock = ctx.svm.get_sysvar::<Clock>();
    future_clock.unix_timestamp = timestamp;

    ctx.svm.set_sysvar(&future_clock);
}

pub fn assert_fixing_error(
    err: &litesvm::types::FailedTransactionMetadata,
    expected: &str,
) {
    let logs = err.meta.logs.join("\n");

    assert!(
        logs.contains(expected),
        "Expected error `{expected}`.\nActual logs:\n{logs}"
    );
}
