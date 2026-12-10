use crate::{error::ErrorCode, state::Config};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct ResumeProgram<'info> {
    pub admin: Signer<'info>,
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
        constraint = config.authority == admin.key() @ ErrorCode::UnauthorizedAdmin,
    )]
    pub config: Account<'info, Config>,
}

impl<'info> ResumeProgram<'info> {
    pub fn resume_program(&mut self) -> Result<()> {
        require!(self.config.paused, ErrorCode::ProgramIsActivate);
        self.config.paused = false;
        Ok(())
    }
}
