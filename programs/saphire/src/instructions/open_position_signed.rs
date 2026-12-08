use crate::error::ErrorCode;
use crate::instructions::position_common::{
    math_error, require_notional_in_bounds, require_open_for_trading, OpenCore,
};
use crate::state::{Config, Market, Origin, Position, Reserve, Side, TraderMargin};
use anchor_lang::prelude::*;
use fra_math::{derive_period, Fra, WeekendOnly};

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DealTerms {
    pub side: Side,
    pub notional: u64,
    pub fixed_rate: u64,
    pub period_start: i64,
    pub period_end: i64,
    pub expires_at: i64,
}

#[derive(Accounts)]
pub struct OpenPositionSigned<'info> {
    #[account(mut)]
    pub trader: Signer<'info>,

    pub operator: Signer<'info>,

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
        constraint = market.operator == operator.key() @ ErrorCode::NotOperator,
    )]
    pub market: Account<'info, Market>,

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

impl<'info> OpenPositionSigned<'info> {
    pub fn open_position_signed(
        &mut self,
        deal: DealTerms,
        bumps: OpenPositionSignedBumps,
    ) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;

        require!(now < deal.expires_at, ErrorCode::OfferExpired);
        require!(now < deal.period_start, ErrorCode::PeriodStarted);
        let period = derive_period(
            now,
            self.market.start_offset_months,
            self.market.tenor_months,
            &WeekendOnly,
        )
        .map_err(math_error)?;
        require!(
            period == (deal.period_start, deal.period_end),
            ErrorCode::BadPeriod
        );

        require_open_for_trading(&self.config, &self.market)?;
        require_notional_in_bounds(
            deal.notional,
            self.market.min_notional,
            self.market.max_notional,
        )?;

        let fra = Fra::init(
            deal.side.into(),
            deal.notional,
            deal.fixed_rate,
            deal.period_start,
            deal.period_end,
        )
        .map_err(math_error)?;

        OpenCore {
            market: &mut self.market,
            reserve: &mut self.reserve,
            trader_margin: &mut self.trader_margin,
            position: &mut self.position,
        }
        .open(fra, Origin::Rfq, now, bumps.position)
    }
}
