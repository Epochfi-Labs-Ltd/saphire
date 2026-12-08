use crate::error::ErrorCode;
use crate::state::{Market, OperatorData, Trader};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::Mint;

#[derive(Accounts)]
pub struct SuspendTrader<'info> {
    pub operator: Signer<'info>,
    /// CHECK: Verified manually in handler via owner, data length, and OperatorData deserialization
    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump
    )]
    pub operator_pda: UncheckedAccount<'info>,
    /// CHECK: Target trader pubkey being suspended; used only as a PDA seed.
    pub trader: UncheckedAccount<'info>,
    pub settlement_mint: InterfaceAccount<'info, Mint>,
    #[account(
        seeds = [b"market".as_ref(), &market.benchmark_id.to_le_bytes() , settlement_mint.key().as_ref(), &market.start_offset_months.to_le_bytes(), &market.tenor_months.to_le_bytes()],
        bump = market.bump
    )]
    pub market: Account<'info, Market>,
    #[account(
        mut,
        seeds = [b"eligible", market.key().as_ref(), trader.key().as_ref()],
        bump = eligibility.bump
    )]
    pub eligibility: Account<'info, Trader>
}

impl<'info> SuspendTrader<'info> {
    pub fn suspend_trade(
        &mut self
    ) -> Result<()> {

        require!(self.eligibility.is_allowed, ErrorCode::AlreadySuspended);
        let operator_info = self.operator_pda.to_account_info();

        require!(
            *operator_info.owner == crate::ID && !operator_info.data_is_empty(),
            ErrorCode::OperatorNotRegistered
        );

        let operator_data = self.operator_pda.try_borrow_data()?;

        let operator_pda = OperatorData::try_deserialize(&mut &operator_data[..])
            .map_err(|_| error!(ErrorCode::OperatorNotRegistered))?;

        require!(operator_pda.active, ErrorCode::OperatorInactive);

        self.eligibility.is_allowed = false;
        Ok(())
    }
}
