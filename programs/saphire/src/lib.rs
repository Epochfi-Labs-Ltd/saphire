pub mod constants;
pub mod error;
pub mod events;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use instructions::*;

declare_id!("F9VadtDtoBZcTn3DACUYAFQMrUYFe6BJp462ssLW1VaV");

#[program]
pub mod saphire {
    use super::*;

    pub fn init_config(
        ctx: Context<InitConfig>,
        protocol_fee_bps: u16,
        rate_ceiling: u64,
    ) -> Result<()> {
        ctx.accounts
            .init_config(protocol_fee_bps, rate_ceiling, ctx.bumps)
    }

    pub fn update_config(
        ctx: Context<UpdateConfig>,
        protocol_fee_bps: Option<u16>,
        rate_ceiling: Option<u64>,
        paused: Option<bool>,
    ) -> Result<()> {
        ctx.accounts
            .update_config(protocol_fee_bps, rate_ceiling, paused)
    }

    pub fn init_trader_margin(ctx: Context<InitTraderMargin>) -> Result<()> {
        ctx.accounts.init_trader_margin(ctx.bumps)
    }

    pub fn deposit_margin(
        ctx: Context<DepositWithdraw>,
        amount: u64,
    ) -> Result<()> {
        ctx.accounts.deposit(amount)
    }

    pub fn withdraw_margin(
        ctx: Context<DepositWithdraw>,
        amount: u64,
    ) -> Result<()> {
        ctx.accounts.withdraw(amount)
    }

    pub fn register_operator(ctx: Context<RegisterOperator>) -> Result<()> {
        ctx.accounts.register_operator(ctx.bumps)
    }

    pub fn deactivate_operator(ctx: Context<DeactivateOperator>) -> Result<()> {
        ctx.accounts.deactivate_operator()
    }

    pub fn create_market(
        ctx: Context<CreateMarket>,
        benchmark_id: u8,
        start_offset_months: u8,
        tenor_months: u8,
        keeper: Pubkey,
        day_count_basis: u16,
        business_day_convention: u8,
        initial_margin_bps: u16,
        operator_commit_bps: u16,
        min_notional: u64,
        max_notional: u64,
        open_interest_cap: u64,
        quote_validity_secs: u32,
        fixing_grace_days: u16,
        early_close_fee_bps: u16,
        max_half_spread_bps: u16,
        index_start_date: i64,
    ) -> Result<()> {
        ctx.accounts.create_market(
            benchmark_id,
            start_offset_months,
            tenor_months,
            *ctx.program_id,
            keeper,
            day_count_basis,
            business_day_convention,
            initial_margin_bps,
            operator_commit_bps,
            min_notional,
            max_notional,
            open_interest_cap,
            quote_validity_secs,
            fixing_grace_days,
            early_close_fee_bps,
            max_half_spread_bps,
            index_start_date,
            ctx.bumps,
        )
    }
}
