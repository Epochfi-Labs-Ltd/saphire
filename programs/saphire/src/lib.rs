pub mod clock;
pub mod constants;
pub mod error;
pub mod events;
pub mod instructions;
pub mod state;

use crate::state::{CreateMarketParams, Side};
use anchor_lang::prelude::*;

pub use instructions::*;

#[cfg(feature = "devnet")]
pub use clock::*;

#[cfg(not(feature = "devnet"))]
declare_id!("F9VadtDtoBZcTn3DACUYAFQMrUYFe6BJp462ssLW1VaV");

#[cfg(feature = "devnet")]
declare_id!("2yiQybNFwRifs7H8U6Xz1j6vLybpH6UTbSFLtgCBJt81");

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
        params: CreateMarketParams,
    ) -> Result<()> {
        ctx.accounts
            .create_market(params, *ctx.program_id, ctx.bumps)
    }

    pub fn open_position(
        ctx: Context<OpenPosition>,
        side: Side,
        notional: u64,
    ) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts.open_position(side, notional, ctx.bumps, now)
    }

    pub fn open_position_signed(
        ctx: Context<OpenPositionSigned>,
        deal: DealTerms,
    ) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts.open_position_signed(deal, ctx.bumps, now)
    }

    pub fn close_position(ctx: Context<ClosePosition>) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts.close_position(now)
    }

    pub fn settle_position(ctx: Context<SettlePosition>) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts.settle_position(now)
    }

    pub fn unwind_position(ctx: Context<UnwindPosition>) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts.unwind_position(ctx.program_id, now)
    }

    pub fn fund_reserve(
        ctx: Context<FundReserve>,
        amount: u64,
    ) -> Result<()> {
        ctx.accounts.fund_reserve(amount)
    }

    pub fn withdraw_reserve(
        ctx: Context<WithdrawReserve>,
        amount: u64,
    ) -> Result<()> {
        ctx.accounts.withdraw_reserve(amount)
    }

    pub fn admit_trader(ctx: Context<AdmitTrader>) -> Result<()> {
        ctx.accounts.admit_trade(ctx.bumps)
    }

    pub fn publish_quote(
        ctx: Context<PublishQuote>,
        fixed_mid: u64,
        half_spread_bps: u16,
        max_notional_at_quote: u64,
    ) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts.publish_quote(
            fixed_mid,
            half_spread_bps,
            max_notional_at_quote,
            ctx.bumps,
            now,
        )
    }

    pub fn halt_market(ctx: Context<HaltMarket>) -> Result<()> {
        ctx.accounts.halt_market()
    }

    pub fn resume_market(ctx: Context<ResumeMarket>) -> Result<()> {
        ctx.accounts.resume_market()
    }

    pub fn pause_program(ctx: Context<PauseProgram>) -> Result<()> {
        ctx.accounts.pause_program()
    }

    pub fn resume_program(ctx: Context<ResumeProgram>) -> Result<()> {
        ctx.accounts.resume_program()
    }

    pub fn publish_fixing(
        ctx: Context<PublishFixing>,
        period_start: i64,
        period_end: i64,
        rate: u64,
        source_hash: [u8; 32],
    ) -> Result<()> {
        let now = clock::now(ctx.remaining_accounts)?;
        ctx.accounts
            .publish_fixing(period_start, period_end, rate, source_hash, ctx.bumps, now)
    }

    #[cfg(feature = "devnet")]
    pub fn set_clock_offset(
        ctx: Context<SetClockOffset>,
        offset_secs: i64,
    ) -> Result<()> {
        ctx.accounts.set_clock_offset(offset_secs, ctx.bumps)
    }
}
