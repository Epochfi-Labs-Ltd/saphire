use crate::error::ErrorCode;
use crate::state::{Config, OperatorData};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct DeactivateOperator<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    /// CHECK: Only used to derive the operator_pda seeds and verify ownership
    pub operator: UncheckedAccount<'info>,
    #[account(
        mut,
        seeds = [b"operator", operator.key().as_ref()],
        bump = operator_pda.bump,
        has_one = operator
    )]
    pub operator_pda: Account<'info, OperatorData>,
    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = config.authority == admin.key() @ ErrorCode::InvalidAdminKey
    )]
    pub config: Account<'info, Config>,
}

impl<'info> DeactivateOperator<'info> {
    pub fn deactivate_operator(&mut self) -> Result<()> {
        require!(
            self.operator_pda.active,
            ErrorCode::OperatorAlreadyDeactivated
        );
        self.operator_pda.active = false;

        Ok(())
    }
}
