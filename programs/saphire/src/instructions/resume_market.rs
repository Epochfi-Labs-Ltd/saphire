use crate::{
    error::ErrorCode,
    state::{Market, MarketStatus, OperatorData},
};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct ResumeMarket<'info> {
    pub operator: Signer<'info>,

    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump = operator_pda.bump,
        constraint = operator_pda.active @ ErrorCode::OperatorInactive,
    )]
    pub operator_pda: Account<'info, OperatorData>,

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
        constraint = market.status == MarketStatus::Halted @ ErrorCode::MarketNotHalted,
    )]
    pub market: Account<'info, Market>,
}

impl<'info> ResumeMarket<'info> {
    pub fn resume_market(&mut self) -> Result<()> {
        self.market.status = MarketStatus::Active;
        Ok(())
    }
}
