use anchor_lang::prelude::*;

use crate::{
    error::ErrorCode,
    state::{Config, Fixing, Market, MarketStatus, OperatorData},
};

#[derive(Accounts)]
#[instruction(period_start: i64, period_end: i64)]
pub struct PublishFixing<'info> {
    #[account(mut)]
    pub operator: Signer<'info>,

    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump = operator_pda.bump,
        constraint = operator_pda.active @ ErrorCode::OperatorInactive,
    )]
    pub operator_pda: Account<'info, OperatorData>,

    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = !config.paused @ ErrorCode::ProgramPaused,
    )]
    pub config: Account<'info, Config>,

    #[account(
        seeds = [
            b"market",
            &market.benchmark_id.to_le_bytes(),
            market.settlement_mint.as_ref(),
            &market.start_offset_months.to_le_bytes(),
            &market.tenor_months.to_le_bytes(),
        ],
        bump = market.bump,
        has_one = operator @ ErrorCode::NotOperator,
        constraint = market.status != MarketStatus::Halted @ ErrorCode::MarketHalted,
    )]
    pub market: Account<'info, Market>,

    #[account(
        init,
        payer = operator,
        space = Fixing::DISCRIMINATOR.len() + Fixing::INIT_SPACE,
        seeds = [
            b"fixing",
            market.key().as_ref(),
            &period_start.to_le_bytes(),
            &period_end.to_le_bytes(),
        ],
        bump,
    )]
    pub fixing: Account<'info, Fixing>,

    pub system_program: Program<'info, System>,
}

impl<'info> PublishFixing<'info> {
    pub fn publish_fixing(
        &mut self,
        period_start: i64,
        period_end: i64,
        rate: u64,
        source_hash: [u8; 32],
        bumps: PublishFixingBumps,
    ) -> Result<()> {
        require!(
            period_start > 0 && period_start < period_end,
            ErrorCode::InvalidParams
        );

        let published_at = Clock::get()?.unix_timestamp;
        require!(published_at >= period_end, ErrorCode::PeriodNotEnded);
        require!(
            rate > 0 && rate <= self.config.rate_ceiling,
            ErrorCode::RateOutOfRange
        );

        self.fixing.set_inner(Fixing {
            market: self.market.key(),
            period_start,
            period_end,
            rate,
            published_at,
            source_hash,
            bump: bumps.fixing,
        });

        Ok(())
    }
}
