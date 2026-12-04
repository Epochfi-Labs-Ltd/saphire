use crate::state::TraderMargin;
use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{Mint, TokenAccount, TokenInterface},
};

#[derive(Accounts)]
pub struct InitTraderMargin<'info> {
    #[account(mut)]
    pub trader: Signer<'info>,

    /// CHECK: only used as a seed for now.
    // TODO(#9): make this `Account<'info, Market>` once Segment A lands the Market struct,
    // and add `eligibility` (seeds `[b"eligible", market, trader]`, `constraint = active @ NotEligible`).
    pub market: UncheckedAccount<'info>,

    // TODO(#9): constrain `address = market.settlement_mint @ WrongMint` once Market exists.
    pub settlement_mint: InterfaceAccount<'info, Mint>,

    #[account(
        init,
        payer = trader,
        space = TraderMargin::DISCRIMINATOR.len() + TraderMargin::INIT_SPACE,
        seeds = [b"margin", market.key().as_ref(), trader.key().as_ref()],
        bump
    )]
    pub trader_margin: Account<'info, TraderMargin>,

    #[account(
        init,
        payer = trader,
        associated_token::mint = settlement_mint,
        associated_token::authority = trader_margin,
        associated_token::token_program = token_program
    )]
    pub margin_vault: InterfaceAccount<'info, TokenAccount>,

    pub system_program: Program<'info, System>,
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

impl<'info> InitTraderMargin<'info> {
    pub fn init_trader_margin(
        &mut self,
        bumps: InitTraderMarginBumps,
    ) -> Result<()> {
        self.trader_margin.set_inner(TraderMargin {
            market: self.market.key(),
            trader: self.trader.key(),
            vault: self.margin_vault.key(),
            balance: 0,
            locked: 0,
            open_positions: 0,
            bump: bumps.trader_margin,
        });

        Ok(())
    }
}
