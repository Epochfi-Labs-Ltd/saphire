use crate::error::ErrorCode;
use crate::events::{MarginDeposited, MarginWithdrawn};
use crate::state::TraderMargin;
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};

/// Shared by `deposit_margin` (IX-12) and `withdraw_margin` (IX-17).
/// Neither reads the market status or `config.paused`: both are allowed while halted or paused.
#[derive(Accounts)]
pub struct DepositWithdraw<'info> {
    pub trader: Signer<'info>,

    #[account(
        mut,
        seeds = [b"margin", trader_margin.market.as_ref(), trader_margin.trader.as_ref()],
        bump = trader_margin.bump,
        has_one = trader @ ErrorCode::NotTrader,
    )]
    pub trader_margin: Account<'info, TraderMargin>,

    #[account(
        mut,
        address = trader_margin.vault,
    )]
    pub margin_vault: InterfaceAccount<'info, TokenAccount>,

    #[account(
        address = margin_vault.mint @ ErrorCode::WrongMint,
    )]
    pub settlement_mint: InterfaceAccount<'info, Mint>,

    #[account(
        mut,
        constraint = trader_token_account.mint == settlement_mint.key() @ ErrorCode::WrongMint,
        constraint = trader_token_account.owner == trader.key() @ ErrorCode::NotTrader,
    )]
    pub trader_token_account: InterfaceAccount<'info, TokenAccount>,

    pub token_program: Interface<'info, TokenInterface>,
}

#[derive(Clone, Copy)]
enum Direction {
    Deposit,
    Withdraw,
}

impl<'info> DepositWithdraw<'info> {
    pub fn deposit(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        // TODO(#9): require an active Eligibility (`[b"eligible", market, trader]`) @ NotEligible
        // once Segment A lands the Eligibility struct. Withdraw must keep skipping it (REQ-26).
        require!(amount > 0, ErrorCode::InvalidParams);

        self.move_tokens(Direction::Deposit, amount)?;
        self.trader_margin.balance = self
            .trader_margin
            .balance
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverflow)?;

        emit!(MarginDeposited {
            market: self.trader_margin.market,
            trader: self.trader.key(),
            amount,
            balance: self.trader_margin.balance,
        });
        Ok(())
    }

    pub fn withdraw(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        require!(amount > 0, ErrorCode::InvalidParams);
        require!(
            amount <= self.trader_margin.free(),
            ErrorCode::InsufficientFreeMargin
        );

        self.move_tokens(Direction::Withdraw, amount)?;
        self.trader_margin.balance -= amount;

        emit!(MarginWithdrawn {
            market: self.trader_margin.market,
            trader: self.trader.key(),
            amount,
            balance: self.trader_margin.balance,
        });
        Ok(())
    }

    fn move_tokens(
        &mut self,
        direction: Direction,
        amount: u64,
    ) -> Result<()> {
        let vault_before = self.margin_vault.amount;

        let market = self.trader_margin.market;
        let trader = self.trader_margin.trader;
        let bump = [self.trader_margin.bump];
        let margin_seeds: &[&[u8]] = &[b"margin", market.as_ref(), trader.as_ref(), &bump];
        let signer_seeds = &[margin_seeds];

        let (from, to, authority) = match direction {
            Direction::Deposit => (
                self.trader_token_account.to_account_info(),
                self.margin_vault.to_account_info(),
                self.trader.to_account_info(),
            ),
            Direction::Withdraw => (
                self.margin_vault.to_account_info(),
                self.trader_token_account.to_account_info(),
                self.trader_margin.to_account_info(),
            ),
        };
        let cpi_context = CpiContext::new(
            self.token_program.key(),
            TransferChecked {
                from,
                mint: self.settlement_mint.to_account_info(),
                to,
                authority,
            },
        );
        let cpi_context = match direction {
            Direction::Deposit => cpi_context,
            Direction::Withdraw => cpi_context.with_signer(signer_seeds),
        };
        transfer_checked(cpi_context, amount, self.settlement_mint.decimals)?;

        self.margin_vault.reload()?;
        let vault_after = self.margin_vault.amount;
        let moved = match direction {
            Direction::Deposit => vault_after.checked_sub(vault_before),
            Direction::Withdraw => vault_before.checked_sub(vault_after),
        };
        require!(moved == Some(amount), ErrorCode::MirrorMismatch);
        Ok(())
    }
}
