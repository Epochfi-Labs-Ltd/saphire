use crate::{error::ErrorCode, state::Config};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct PauseProgram<'info> {
    pub admin: Signer<'info>,
    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump,
        constraint = config.authority == admin.key() @ ErrorCode::UnauthorizedAdmin,
    )]
    pub config: Account<'info, Config>,
}

impl<'info> PauseProgram<'info> {
    pub fn pause_program(&mut self) -> Result<()> {
        require!(!self.config.paused, ErrorCode::ProgramAlreadyPaused);
        self.config.paused = true;
        Ok(())
    }
}
