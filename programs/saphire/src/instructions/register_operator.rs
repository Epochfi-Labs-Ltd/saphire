use crate::{
    error::ErrorCode,
    state::{Config, OperatorData},
};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct RegisterOperator<'info> {
    pub admin: Signer<'info>,
    #[account(mut)]
    pub operator: Signer<'info>,
    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = config.authority == admin.key() @ ErrorCode::InvalidAdminKey
    )]
    pub config: Account<'info, Config>,
    #[account(
        init,
        payer = operator,
        seeds = [b"operator", operator.key().as_ref()],
        space = OperatorData::DISCRIMINATOR.len() + OperatorData::INIT_SPACE,
        bump
    )]
    pub operator_pda: Account<'info, OperatorData>,
    pub system_program: Program<'info, System>,
}

impl<'info> RegisterOperator<'info> {
    pub fn register_operator(
        &mut self,
        bumps: RegisterOperatorBumps,
    ) -> Result<()> {
        require!(
            self.admin.key() == self.config.authority,
            ErrorCode::InvalidAdminKey
        );

        self.operator_pda.set_inner(OperatorData {
            active: true,
            bump: bumps.operator_pda,
            operator: self.operator.key(),
        });

        Ok(())
    }
}
