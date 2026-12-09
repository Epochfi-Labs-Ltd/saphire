use crate::error::ErrorCode;
use crate::state::{Market, OperatorData, Trader};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::Mint;

#[derive(Accounts)]
pub struct AdmitTrader<'info> {
    #[account(mut)]
    pub operator: Signer<'info>,
    /// CHECK: Verified manually in handler via owner, data length, and OperatorData deserialization
    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump
    )]
    pub operator_pda: UncheckedAccount<'info>,
    /// CHECK: Target trader pubkey being admitted; used only as a PDA seed.
    pub trader: UncheckedAccount<'info>,
    pub settlement_mint: InterfaceAccount<'info, Mint>,
    #[account(
        seeds = [b"market".as_ref(), &market.benchmark_id.to_le_bytes() , settlement_mint.key().as_ref(), &market.start_offset_months.to_le_bytes(), &market.tenor_months.to_le_bytes()],
        bump = market.bump
    )]
    pub market: Account<'info, Market>,
    #[account(
        init_if_needed,
        payer = operator,
        space = Trader::DISCRIMINATOR.len() + Trader::INIT_SPACE,
        seeds = [b"eligible", market.key().as_ref(), trader.key().as_ref()],
        bump
    )]
    pub eligibility: Account<'info, Trader>,
    pub system_program: Program<'info, System>,
}

impl<'info> AdmitTrader<'info> {
    pub fn admit_trade(
        &mut self,
        bumps: AdmitTraderBumps,
    ) -> Result<()> {
        let operator_info = self.operator_pda.to_account_info();

        require!(
            *operator_info.owner == crate::ID && !operator_info.data_is_empty(),
            ErrorCode::OperatorNotRegistered
        );

        let operator_data = self.operator_pda.try_borrow_data()?;

        let operator_pda = OperatorData::try_deserialize(&mut &operator_data[..])
            .map_err(|_| error!(ErrorCode::OperatorNotRegistered))?;

        require!(operator_pda.active, ErrorCode::OperatorInactive);

        if self.eligibility.is_allowed {
            return Ok(());
        }

        self.eligibility.set_inner(Trader {
            is_allowed: true,
            bump: bumps.eligibility,
        });
        Ok(())
    }
}
