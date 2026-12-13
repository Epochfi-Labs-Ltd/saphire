use crate::state::{Market, Reserve};
use crate::{error::ErrorCode, state::OperatorData};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};

#[derive(Accounts)]
pub struct WithdrawReserve<'info> {
    #[account(mut)]
    pub operator: Signer<'info>,
    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump = operator_pda.bump
    )]
    pub operator_pda: Account<'info, OperatorData>,
    #[account(constraint = market.operator == operator.key() @ ErrorCode::NotOperator)]
    pub market: Account<'info, Market>,
    #[account(
        mut,
        seeds = [b"reserve", market.key().as_ref()],
        bump = reserve.bump
    )]
    pub reserve: Account<'info, Reserve>,
    #[account(
        address = market.settlement_mint @ ErrorCode::WrongMint
    )]
    pub settlement_mint: InterfaceAccount<'info, Mint>,
    #[account(
        mut,
        associated_token::mint = settlement_mint,
        associated_token::authority = reserve,
        associated_token::token_program = token_program
    )]
    pub reserve_vault: InterfaceAccount<'info, TokenAccount>,
    #[account(
        mut,
        associated_token::mint = settlement_mint,
        associated_token::authority = operator,
        associated_token::token_program = token_program
    )]
    pub operator_ata: InterfaceAccount<'info, TokenAccount>,
    pub token_program: Interface<'info, TokenInterface>,
}

impl<'info> WithdrawReserve<'info> {
    pub fn withdraw_reserve(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        require!(amount > 0, ErrorCode::InvalidParams);
        require!(self.operator_pda.active, ErrorCode::OperatorInactive);
        // check if reserve_vault has sufficient balance to withdraw
        require!(
            self.reserve_vault.amount >= amount,
            ErrorCode::InsufficientWithdrawable
        );
        let withdrawable_amount = self
            .reserve
            .balance
            .checked_sub(self.reserve.committed)
            .ok_or(ErrorCode::InsufficientWithdrawable)?;
        require!(
            amount <= withdrawable_amount,
            ErrorCode::InsufficientWithdrawable
        );
        // transfer token
        let cpi_accounts = TransferChecked {
            from: self.reserve_vault.to_account_info(),
            mint: self.settlement_mint.to_account_info(),
            to: self.operator_ata.to_account_info(),
            authority: self.reserve.to_account_info(),
        };
        let market = self.market.key();
        let seeds: &[&[u8]] = &[b"reserve", market.as_ref(), &[self.reserve.bump]];
        let signer_seeds = &[seeds];
        let cpi_ctx =
            CpiContext::new_with_signer(self.token_program.key(), cpi_accounts, signer_seeds);
        transfer_checked(cpi_ctx, amount, self.settlement_mint.decimals)?;

        self.reserve.balance = self
            .reserve
            .balance
            .checked_sub(amount)
            .ok_or(ErrorCode::MathOverflow)?;

        Ok(())
    }
}
