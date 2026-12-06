use anchor_lang::{
    prelude::*, solana_program::instruction::Instruction, InstructionData, ToAccountMetas,
};

use anchor_spl::{associated_token::AssociatedToken, token::ID as TOKEN_PROGRAM_ID};

use solana_keypair::Keypair;
use solana_signer::Signer;

use crate::fixtures::TestContext;

#[derive(Clone)]
pub struct CreateMarketParams {
    pub benchmark_id: u8,
    pub start_offset_months: u8,
    pub tenor_months: u8,
    pub keeper: Pubkey,
    pub day_count_basis: u16,
    pub business_day_convention: u8,
    pub initial_margin_bps: u16,
    pub operator_commit_bps: u16,
    pub min_notional: u64,
    pub max_notional: u64,
    pub open_interest_cap: u64,
    pub quote_validity_secs: u32,
    pub fixing_grace_days: u16,
    pub early_close_fee_bps: u16,
    pub max_half_spread_bps: u16,
    pub index_start_date: i64,
}

impl CreateMarketParams {
    pub fn new(keeper: Pubkey) -> Self {
        Self {
            benchmark_id: 1,
            start_offset_months: 3,
            tenor_months: 6,
            keeper,
            day_count_basis: 360,
            business_day_convention: 1,
            initial_margin_bps: 200,
            operator_commit_bps: 200,
            min_notional: 10_000_000_000,
            max_notional: 5_000_000_000_000,
            open_interest_cap: 50_000_000_000_000,
            quote_validity_secs: 86_400,
            fixing_grace_days: 5,
            early_close_fee_bps: 5,
            max_half_spread_bps: 10,
            index_start_date: 1_800_000_000,
        }
    }
}

pub struct MarketAddresses {
    pub config: Pubkey,
    pub operator_pda: Pubkey,
    pub market: Pubkey,
    pub reserve: Pubkey,
    pub reserve_vault: Pubkey,
    pub market_bump: u8,
    pub reserve_bump: u8,
}

pub fn market_addresses(
    program_id: &Pubkey,
    operator: &Pubkey,
    settlement_mint: &Pubkey,
    params: &CreateMarketParams,
) -> MarketAddresses {
    let (config, _) = Pubkey::find_program_address(&[b"config"], program_id);

    let (operator_pda, _) =
        Pubkey::find_program_address(&[b"operator", operator.as_ref()], program_id);

    let benchmark_bytes = params.benchmark_id.to_le_bytes();
    let start_bytes = params.start_offset_months.to_le_bytes();
    let tenor_bytes = params.tenor_months.to_le_bytes();

    let (market, market_bump) = Pubkey::find_program_address(
        &[
            b"market",
            &benchmark_bytes,
            settlement_mint.as_ref(),
            &start_bytes,
            &tenor_bytes,
        ],
        program_id,
    );

    let (reserve, reserve_bump) =
        Pubkey::find_program_address(&[b"reserve", market.as_ref()], program_id);

    let reserve_vault = anchor_spl::associated_token::get_associated_token_address_with_program_id(
        &reserve,
        settlement_mint,
        &TOKEN_PROGRAM_ID,
    );

    MarketAddresses {
        config,
        operator_pda,
        market,
        reserve,
        reserve_vault,
        market_bump,
        reserve_bump,
    }
}

pub fn create_market_instruction(
    program_id: &Pubkey,
    operator: &Pubkey,
    settlement_mint: &Pubkey,
    params: &CreateMarketParams,
) -> Instruction {
    let addresses = market_addresses(program_id, operator, settlement_mint, params);
    let params = saphire::state::CreateMarketParams {
        benchmark_id: params.benchmark_id,
        start_offset_months: params.start_offset_months,
        tenor_months: params.tenor_months,
        keeper: params.keeper,
        day_count_basis: params.day_count_basis,
        business_day_convention: params.business_day_convention,
        initial_margin_bps: params.initial_margin_bps,
        operator_commit_bps: params.operator_commit_bps,
        min_notional: params.min_notional,
        max_notional: params.max_notional,
        open_interest_cap: params.open_interest_cap,
        quote_validity_secs: params.quote_validity_secs,
        fixing_grace_days: params.fixing_grace_days,
        early_close_fee_bps: params.early_close_fee_bps,
        max_half_spread_bps: params.max_half_spread_bps,
        index_start_date: params.index_start_date,
    };

    Instruction {
        program_id: *program_id,

        accounts: saphire::accounts::CreateMarket {
            operator: *operator,
            operator_pda: addresses.operator_pda,
            config: addresses.config,
            settlement_mint: *settlement_mint,
            market: addresses.market,
            reserve: addresses.reserve,
            reserve_vault: addresses.reserve_vault,
            system_program: anchor_lang::system_program::ID,
            token_program: TOKEN_PROGRAM_ID,
            associated_token_program: AssociatedToken::id(),
        }
        .to_account_metas(None),

        data: saphire::instruction::CreateMarket { params }.data(),
    }
}

pub fn create_test_market(
    ctx: &mut TestContext,
    operator: &Keypair,
    settlement_mint: &Pubkey,
    params: &CreateMarketParams,
) -> litesvm::types::TransactionResult {
    let ix =
        create_market_instruction(&ctx.program_id, &operator.pubkey(), settlement_mint, params);

    ctx.send(&[ix], &[operator])
}
