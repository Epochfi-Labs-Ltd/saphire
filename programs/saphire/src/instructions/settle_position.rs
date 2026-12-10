use crate::error::ErrorCode;
use crate::events::PositionSettled;
use crate::instructions::position_common::{math_error, release_position, Payout};
use crate::state::{Fixing, Market, Position, PositionStatus, Reserve, TraderMargin};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};
use fra_math::Fra;

#[derive(Accounts)]
pub struct SettlePosition<'info> {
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
        mut,
        seeds = [b"margin", market.key().as_ref(), position.trader.as_ref()],
        bump = trader_margin.bump,
    )]
    pub trader_margin: Account<'info, TraderMargin>,

    #[account(
        mut,
        address = trader_margin.vault,
    )]
    pub margin_vault: InterfaceAccount<'info, TokenAccount>,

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
    )]
    pub position: Account<'info, Position>,

    #[account(
        seeds = [
            b"fixing",
            market.key().as_ref(),
            &position.period_start.to_le_bytes(),
            &position.period_end.to_le_bytes(),
        ],
        bump = fixing.bump,
    )]
    pub fixing: Account<'info, Fixing>,

    pub token_program: Interface<'info, TokenInterface>,
}

impl<'info> SettlePosition<'info> {
    pub fn settle_position(&mut self) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let position = &self.position;

        require!(position.status == PositionStatus::Open, ErrorCode::NotOpen);
        require!(now >= position.period_end, ErrorCode::PeriodNotEnded);

        let fra = Fra {
            side: position.side.into(),
            notional: position.notional,
            fixed_rate: position.fixed_rate,
            period_start: position.period_start,
            period_end: position.period_end,
            days: position.day_count_days,
        };
        // TODO(#52): charge the settlement fee.
        let net = fra
            .settlement(
                self.fixing.rate,
                position.locked_margin,
                position.committed_reserve,
            )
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
        position.status = PositionStatus::Settled;
        position.settled_amount = settled_amount;
        position.settled_at = now;

        emit!(PositionSettled {
            market: position.market,
            trader: position.trader,
            position: position.key(),
            fixing_rate: self.fixing.rate,
            settled_amount,
            settled_at: now,
        });
        Ok(())
    }
}
