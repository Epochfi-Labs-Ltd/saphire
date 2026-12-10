use crate::error::ErrorCode;
use crate::events::PositionClosed;
use crate::instructions::position_common::{
    fra_quote, math_error, release_position, require_fresh_quote, Payout,
};
use crate::state::{Market, Position, PositionStatus, Quote, Reserve, TraderMargin};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};
use fra_math::Fra;

#[derive(Accounts)]
pub struct ClosePosition<'info> {
    pub trader: Signer<'info>,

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

    #[account(
        mut,
        seeds = [b"margin", trader_margin.market.as_ref(), trader_margin.trader.as_ref()],
        bump = trader_margin.bump,
        has_one = market,
        has_one = trader @ ErrorCode::NotTrader,
    )]
    pub trader_margin: Account<'info, TraderMargin>,

    #[account(
        mut,
        address = trader_margin.vault,
    )]
    pub margin_vault: InterfaceAccount<'info, TokenAccount>,

    #[account(
        mut,
        seeds = [b"reserve", market.key().as_ref()],
        bump = reserve.bump,
    )]
    pub reserve: Account<'info, Reserve>,

    #[account(
        mut,
        address = reserve.vault,
    )]
    pub reserve_vault: InterfaceAccount<'info, TokenAccount>,

    #[account(
        address = market.settlement_mint @ ErrorCode::WrongMint,
    )]
    pub settlement_mint: InterfaceAccount<'info, Mint>,

    #[account(
        mut,
        seeds = [
            b"position",
            position.market.as_ref(),
            position.trader.as_ref(),
            &position.nonce.to_le_bytes(),
        ],
        bump = position.bump,
        has_one = market,
        has_one = trader @ ErrorCode::NotTrader,
    )]
    pub position: Account<'info, Position>,

    pub token_program: Interface<'info, TokenInterface>,
}

impl<'info> ClosePosition<'info> {
    pub fn close_position(&mut self) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let position = &self.position;

        require!(position.status == PositionStatus::Open, ErrorCode::NotOpen);
        require!(now < position.period_end, ErrorCode::UseSettle);
        require_fresh_quote(&self.quote, &self.market, now)?;

        let fra = Fra {
            side: position.side.into(),
            notional: position.notional,
            fixed_rate: position.fixed_rate,
            period_start: position.period_start,
            period_end: position.period_end,
            days: position.day_count_days,
        };
        let quote = fra_quote(&self.quote);
        let close_rate = quote.rate_for(fra.side.opposite()).map_err(math_error)?;
        // TODO(#52): charge the market's early-close fee.
        let net = fra
            .early_close(quote, 0, position.locked_margin, position.committed_reserve)
            .map_err(math_error)?;
        let settled_amount = Payout {
            reserve: &mut self.reserve,
            reserve_vault: &mut self.reserve_vault,
            trader_margin: &mut self.trader_margin,
            margin_vault: &mut self.margin_vault,
            settlement_mint: &self.settlement_mint,
            token_program: &self.token_program,
        }
        .pay(net)?;

        release_position(
            &mut self.market,
            &mut self.reserve,
            &mut self.trader_margin,
            &self.position,
        )?;

        let position = &mut self.position;
        position.status = PositionStatus::Closed;
        position.settled_amount = settled_amount;
        position.settled_at = now;

        emit!(PositionClosed {
            market: position.market,
            trader: position.trader,
            position: position.key(),
            close_rate,
            settled_amount,
            settled_at: now,
        });
        Ok(())
    }
}
