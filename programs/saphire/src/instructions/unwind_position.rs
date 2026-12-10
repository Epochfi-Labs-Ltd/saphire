use crate::error::ErrorCode;
use crate::events::PositionUnwound;
use crate::instructions::position_common::release_position;
use crate::state::{Market, Position, PositionStatus, Reserve, TraderMargin};
use anchor_lang::prelude::*;
use fra_math::SECONDS_PER_DAY;

#[derive(Accounts)]
pub struct UnwindPosition<'info> {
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
        seeds = [b"margin", market.key().as_ref(), position.trader.as_ref()],
        bump = trader_margin.bump,
    )]
    pub trader_margin: Account<'info, TraderMargin>,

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

    /// CHECK: must be the position's Fixing PDA and hold no data; checked in the handler.
    pub fixing: UncheckedAccount<'info>,
}

impl<'info> UnwindPosition<'info> {
    pub fn unwind_position(
        &mut self,
        program_id: &Pubkey,
    ) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let position = &self.position;

        require!(position.status == PositionStatus::Open, ErrorCode::NotOpen);
        let grace_end = i64::from(self.market.fixing_grace_days)
            .checked_mul(SECONDS_PER_DAY)
            .and_then(|grace| position.period_end.checked_add(grace))
            .ok_or(ErrorCode::MathOverflow)?;
        require!(now >= grace_end, ErrorCode::GraceNotElapsed);

        let (fixing, _) = Pubkey::find_program_address(
            &[
                b"fixing",
                position.market.as_ref(),
                &position.period_start.to_le_bytes(),
                &position.period_end.to_le_bytes(),
            ],
            program_id,
        );
        require_keys_eq!(self.fixing.key(), fixing, ErrorCode::BadFixingAddress);
        require!(self.fixing.data_is_empty(), ErrorCode::FixingExists);

        release_position(
            &mut self.market,
            &mut self.reserve,
            &mut self.trader_margin,
            &self.position,
        )?;

        let position = &mut self.position;
        position.status = PositionStatus::Unwound;
        position.settled_amount = 0;
        position.settled_at = now;

        emit!(PositionUnwound {
            market: position.market,
            trader: position.trader,
            position: position.key(),
            settled_at: now,
        });
        Ok(())
    }
}
