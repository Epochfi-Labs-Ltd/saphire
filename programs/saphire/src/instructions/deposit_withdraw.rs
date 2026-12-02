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

impl<'info> DepositWithdraw<'info> {
    pub fn deposit(&mut self, amount: u64) -> Result<()> {
        // TODO(#9): require an active Eligibility (`[b"eligible", market, trader]`) @ NotEligible
        // once Segment A lands the Eligibility struct. Withdraw must keep skipping it (REQ-26).
        require!(amount > 0, ErrorCode::InvalidParams);

        let vault_before = self.margin_vault.amount;
        transfer_checked(
            CpiContext::new(
                self.token_program.key(),
                TransferChecked {
                    from: self.trader_token_account.to_account_info(),
                    mint: self.settlement_mint.to_account_info(),
                    to: self.margin_vault.to_account_info(),
                    authority: self.trader.to_account_info(),
                },
            ),
            amount,
            self.settlement_mint.decimals,
        )?;

        self.trader_margin.balance = self
            .trader_margin
            .balance
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverflow)?;
        self.assert_vault_moved(vault_before, amount, true)?;

        emit!(MarginDeposited {
            market: self.trader_margin.market,
            trader: self.trader.key(),
            amount,
            balance: self.trader_margin.balance,
        });
        Ok(())
    }

    pub fn withdraw(&mut self, amount: u64) -> Result<()> {
        require!(amount > 0, ErrorCode::InvalidParams);
        require!(
            amount <= self.trader_margin.free(),
            ErrorCode::InsufficientFreeMargin
        );

        let vault_before = self.margin_vault.amount;
        let market = self.trader_margin.market;
        let trader = self.trader.key();
        let signer_seeds: &[&[&[u8]]] = &[&[
            b"margin",
            market.as_ref(),
            trader.as_ref(),
            &[self.trader_margin.bump],
        ]];
        transfer_checked(
            CpiContext::new_with_signer(
                self.token_program.key(),
                TransferChecked {
                    from: self.margin_vault.to_account_info(),
                    mint: self.settlement_mint.to_account_info(),
                    to: self.trader_token_account.to_account_info(),
                    authority: self.trader_margin.to_account_info(),
                },
                signer_seeds,
            ),
            amount,
            self.settlement_mint.decimals,
        )?;

        // Cannot underflow: amount <= free() <= balance.
        self.trader_margin.balance -= amount;
        self.assert_vault_moved(vault_before, amount, false)?;

        emit!(MarginWithdrawn {
            market,
            trader,
            amount,
            balance: self.trader_margin.balance,
        });
        Ok(())
    }

    /// Checks the vault moved by exactly `amount` (catches transfer fees and other short transfers).
    /// Compares the change rather than `balance == vault.amount`: anyone can send tokens to the
    /// vault, and an exact-equality check would then refuse every later deposit and withdraw.
    fn assert_vault_moved(&mut self, vault_before: u64, amount: u64, inbound: bool) -> Result<()> {
        self.margin_vault.reload()?;
        let vault_after = self.margin_vault.amount;
        let moved = if inbound {
            vault_after.checked_sub(vault_before)
        } else {
            vault_before.checked_sub(vault_after)
        };
        require!(moved == Some(amount), ErrorCode::MirrorMismatch);
        Ok(())
    }
}
