use crate::error::ErrorCode;
use crate::instructions::position_common::{
    math_error, require_notional_in_bounds, require_open_for_trading, OpenCore,
};
use crate::state::{Config, Market, Origin, Position, Quote, Reserve, Side, TraderMargin};
use anchor_lang::prelude::*;
use fra_math::{Fra, WeekendOnly};

#[derive(Accounts)]
pub struct OpenPosition<'info> {
    #[account(mut)]
    pub trader: Signer<'info>,

    #[account(
        seeds = [b"config"],
        bump = config.bump,
    )]
    pub config: Account<'info, Config>,

    #[account(
        mut,
        seeds = [
            b"market",
            &market.benchmark_id.to_le_bytes(),
            market.settlement_mint.as_ref(),
            &market.start_offset_months.to_le_bytes(),
            &market.tenor_months.to_le_bytes(),
        ],
        bump = market.bump,
    )]
    pub market: Account<'info, Market>,

    #[account(
        seeds = [b"quote", market.key().as_ref()],
        bump = quote.bump,
        has_one = market,
    )]
    pub quote: Account<'info, Quote>,

    // TODO(#21): require an active Eligibility (`[b"eligible", market, trader]`) @ NotEligible.
    #[account(
        mut,
        seeds = [b"margin", market.key().as_ref(), trader.key().as_ref()],
        bump = trader_margin.bump,
        has_one = trader @ ErrorCode::NotTrader,
    )]
    pub trader_margin: Account<'info, TraderMargin>,

    #[account(
        mut,
        seeds = [b"reserve", market.key().as_ref()],
        bump = reserve.bump,
    )]
    pub reserve: Account<'info, Reserve>,

    #[account(
        init,
        payer = trader,
        space = Position::DISCRIMINATOR.len() + Position::INIT_SPACE,
        seeds = [
            b"position",
            market.key().as_ref(),
            trader.key().as_ref(),
            &market.position_count.to_le_bytes(),
        ],
        bump,
    )]
    pub position: Account<'info, Position>,

    pub system_program: Program<'info, System>,
}

impl<'info> OpenPosition<'info> {
    pub fn open_position(
        &mut self,
        side: Side,
        notional: u64,
        bumps: OpenPositionBumps,
    ) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;

        require_open_for_trading(&self.config, &self.market)?;

        let quote = &self.quote;
        let age = now
            .checked_sub(quote.published_at)
            .ok_or(ErrorCode::MathOverflow)?;
        require!(
            quote.published_at > 0 && age <= i64::from(self.market.quote_validity_secs),
            ErrorCode::QuoteStale
        );

        require_notional_in_bounds(
            notional,
            self.market.min_notional,
            self.market.max_notional.min(quote.max_notional_at_quote),
        )?;

        let fra = Fra::at_quote(
            fra_math::Quote {
                fixed_mid: quote.fixed_mid,
                half_spread_bps: quote.half_spread_bps,
            },
            side.into(),
            notional,
            now,
            self.market.start_offset_months,
            self.market.tenor_months,
            &WeekendOnly,
        )
        .map_err(math_error)?;

        OpenCore {
            market: &mut self.market,
            reserve: &mut self.reserve,
            trader_margin: &mut self.trader_margin,
            position: &mut self.position,
        }
        .open(fra, Origin::Quote, now, bumps.position)
    }
}
