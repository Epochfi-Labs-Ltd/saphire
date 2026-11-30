use crate::error::ErrorCode;
use crate::state::Config;
use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{Mint, TokenAccount, TokenInterface},
};

#[derive(Accounts)]
pub struct InitConfig<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,

    #[account(
        init,
        payer = admin,
        seeds = [b"config"],
        space = Config::DISCRIMINATOR.len() + Config::INIT_SPACE,
        bump
    )]
    pub config: Account<'info, Config>,

    pub mint_address: InterfaceAccount<'info, Mint>,

    #[account(
        init,
        payer = admin,
        associated_token::mint = mint_address,
        associated_token::authority = config,
        associated_token::token_program = token_program
    )]
    pub fee_vault: InterfaceAccount<'info, TokenAccount>, // hold fees in USDC

    pub system_program: Program<'info, System>,
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

impl<'info> InitConfig<'info> {
    pub fn init_config(
        &mut self,
        protocol_fee_bps: u16,
        rate_ceiling: u64,
        bumps: InitConfigBumps,
    ) -> Result<()> {
        // skip admin check by assumming only admin can create the Config
        require!(
            protocol_fee_bps > 0 && protocol_fee_bps <= 10_000,
            ErrorCode::InvalidParams
        );
        require!(rate_ceiling > 0, ErrorCode::InvalidParams);

        self.config.set_inner(Config {
            authority: *self.admin.key,
            protocol_fee_bps,
            fee_vault: self.fee_vault.key(),
            rate_ceiling,
            paused: false,
            bump: bumps.config,
        });

        Ok(())
    }
}
