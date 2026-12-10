use anchor_lang::prelude::*;

use crate::error::ErrorCode;
use crate::state::{Config, Market, MarketStatus, OperatorData, Quote};

#[derive(Accounts)]
pub struct PublishQuote<'info> {
    #[account(mut)]
    pub operator: Signer<'info>,

    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump = operator_pda.bump,
        constraint = operator_pda.active @ ErrorCode::OperatorInactive,
    )]
    pub operator_pda: Account<'info, OperatorData>,

    #[account(
        seeds = [
            b"market",
            &market.benchmark_id.to_le_bytes(),
            market.settlement_mint.as_ref(),
            &market.start_offset_months.to_le_bytes(),
            &market.tenor_months.to_le_bytes(),
        ],
        bump = market.bump,
        constraint = market.operator == operator.key() @ ErrorCode::UnauthorizedAccess,
        constraint = market.status == MarketStatus::Active @ ErrorCode::MarketNotActive,
    )]
    pub market: Account<'info, Market>,

    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = !config.paused @ ErrorCode::ProgramPaused,
    )]
    pub config: Account<'info, Config>,

    #[account(
        init_if_needed,
        payer = operator,
        space = Quote::DISCRIMINATOR.len() + Quote::INIT_SPACE,
        seeds = [b"quote", market.key().as_ref()],
        bump,
    )]
    pub quote: Account<'info, Quote>,

    pub system_program: Program<'info, System>,
}

impl<'info> PublishQuote<'info> {
    pub fn publish_quote(
        &mut self,
        fixed_mid: u64,
        half_spread_bps: u16,
        max_notional_at_quote: u64,
        bumps: PublishQuoteBumps,
    ) -> Result<()> {
        require!(
            half_spread_bps <= self.market.max_half_spread_bps,
            ErrorCode::SpreadTooHigh
        );
        require!(
            fixed_mid > 0 && fixed_mid <= self.config.rate_ceiling,
            ErrorCode::RateOutOfRange
        );
        require!(max_notional_at_quote > 0, ErrorCode::InvalidNotional);

        let published_at = Clock::get()?.unix_timestamp;

        self.quote.set_inner(Quote {
            market: self.market.key(),
            fixed_mid,
            half_spread_bps,
            max_notional_at_quote,
            published_at,
            bump: bumps.quote,
        });

        Ok(())
    }
}
