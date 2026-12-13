use crate::state::{Market, Reserve};
use crate::{error::ErrorCode, state::OperatorData};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};

#[derive(Accounts)]
pub struct FundReserve<'info> {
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

impl<'info> FundReserve<'info> {
    pub fn fund_reserve(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        require!(amount > 0, ErrorCode::InvalidParams);
        require!(self.operator_pda.active, ErrorCode::OperatorInactive);
        // check if ata has sufficient balance
        require!(
            self.operator_ata.amount >= amount,
            ErrorCode::InsufficientBalanceForFunding
        );
        // transfer token
        let cpi_accounts = TransferChecked {
            from: self.operator_ata.to_account_info(),
            mint: self.settlement_mint.to_account_info(),
            to: self.reserve_vault.to_account_info(),
            authority: self.operator.to_account_info(),
        };
        let cpi_ctx = CpiContext::new(self.token_program.key(), cpi_accounts);
        transfer_checked(cpi_ctx, amount, self.settlement_mint.decimals)?;

        self.reserve.balance = self
            .reserve
            .balance
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverflow)?;
        Ok(())
    }
}
