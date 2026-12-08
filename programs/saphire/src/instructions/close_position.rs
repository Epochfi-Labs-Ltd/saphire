use crate::error::ErrorCode;
use crate::events::PositionClosed;
use crate::instructions::position_common::{fra_quote, math_error, require_fresh_quote};
use crate::state::{Market, Position, PositionStatus, Quote, Reserve, TraderMargin};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};
use fra_math::Fra;

#[derive(Accounts)]
pub struct ClosePosition<'info> {
    pub trader: Signer<'info>,

    #[account(
        mut,
        seeds = [
            b"market",
            &market.benchmark_id.to_le_bytes(),
            market.settlement_mint.as_ref(),
            &market.start_offset_months.to_le_bytes(),
            &market.tenor_months.to_le_bytes(),
        ],
        bump = market.bump,
    )]
    pub market: Account<'info, Market>,

    #[account(
        seeds = [b"quote", market.key().as_ref()],
        bump = quote.bump,
        has_one = market,
    )]
    pub quote: Account<'info, Quote>,

    #[account(
        mut,
        seeds = [b"margin", trader_margin.market.as_ref(), trader_margin.trader.as_ref()],
        bump = trader_margin.bump,
        has_one = market,
        has_one = trader @ ErrorCode::NotTrader,
    )]
    pub trader_margin: Account<'info, TraderMargin>,

    #[account(
        mut,
        address = trader_margin.vault,
    )]
    pub margin_vault: InterfaceAccount<'info, TokenAccount>,

    #[account(
        mut,
        seeds = [b"reserve", market.key().as_ref()],
        bump = reserve.bump,
    )]
    pub reserve: Account<'info, Reserve>,

    #[account(
        mut,
        address = reserve.vault,
    )]
    pub reserve_vault: InterfaceAccount<'info, TokenAccount>,

    #[account(
        address = market.settlement_mint @ ErrorCode::WrongMint,
    )]
    pub settlement_mint: InterfaceAccount<'info, Mint>,

    #[account(
        mut,
        seeds = [
            b"position",
            position.market.as_ref(),
            position.trader.as_ref(),
            &position.nonce.to_le_bytes(),
        ],
        bump = position.bump,
        has_one = market,
        has_one = trader @ ErrorCode::NotTrader,
    )]
    pub position: Account<'info, Position>,

    pub token_program: Interface<'info, TokenInterface>,
}

impl<'info> ClosePosition<'info> {
    pub fn close_position(&mut self) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let position = &self.position;

        require!(position.status == PositionStatus::Open, ErrorCode::NotOpen);
        require!(now < position.period_end, ErrorCode::UseSettle);
        require_fresh_quote(&self.quote, &self.market, now)?;

        let fra = Fra {
            side: position.side.into(),
            notional: position.notional,
            fixed_rate: position.fixed_rate,
            period_start: position.period_start,
            period_end: position.period_end,
            days: position.day_count_days,
        };
        let quote = fra_quote(&self.quote);
        let close_rate = quote.rate_for(fra.side.opposite()).map_err(math_error)?;
        // TODO(#52): charge the market's early-close fee.
        let net = fra
            .early_close(quote, 0, position.locked_margin, position.committed_reserve)
            .map_err(math_error)?;
        let settled_amount = i64::try_from(net).map_err(|_| ErrorCode::MathOverflow)?;
        let amount = u64::try_from(net.unsigned_abs()).map_err(|_| ErrorCode::MathOverflow)?;

        if net > 0 {
            self.pay_trader(amount)?;
        } else if net < 0 {
            self.pay_reserve(amount)?;
        }

        let position = &self.position;
        let margin = &mut self.trader_margin;
        margin.locked = margin
            .locked
            .checked_sub(position.locked_margin)
            .ok_or(ErrorCode::MathOverflow)?;
        margin.open_positions = margin
            .open_positions
            .checked_sub(1)
            .ok_or(ErrorCode::MathOverflow)?;
        self.reserve.committed = self
            .reserve
            .committed
            .checked_sub(position.committed_reserve)
            .ok_or(ErrorCode::MathOverflow)?;
        self.market.open_interest = self
            .market
            .open_interest
            .checked_sub(position.notional)
            .ok_or(ErrorCode::MathOverflow)?;

        let position = &mut self.position;
        position.status = PositionStatus::Closed;
        position.settled_amount = settled_amount;
        position.settled_at = now;

        emit!(PositionClosed {
            market: position.market,
            trader: position.trader,
            position: position.key(),
            close_rate,
            settled_amount,
            settled_at: now,
        });
        Ok(())
    }

    fn pay_trader(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        let market = self.market.key();
        let bump = [self.reserve.bump];
        let seeds: &[&[u8]] = &[b"reserve", market.as_ref(), &bump];
        let (margin_before, reserve_before) = (self.margin_vault.amount, self.reserve_vault.amount);

        self.transfer(
            self.reserve_vault.to_account_info(),
            self.margin_vault.to_account_info(),
            self.reserve.to_account_info(),
            seeds,
            amount,
        )?;

        self.reserve.balance = self
            .reserve
            .balance
            .checked_sub(amount)
            .ok_or(ErrorCode::MathOverflow)?;
        self.trader_margin.balance = self
            .trader_margin
            .balance
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverflow)?;
        self.check_vaults_moved(margin_before, reserve_before, amount, true)
    }

    fn pay_reserve(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        let market = self.trader_margin.market;
        let trader = self.trader_margin.trader;
        let bump = [self.trader_margin.bump];
        let seeds: &[&[u8]] = &[b"margin", market.as_ref(), trader.as_ref(), &bump];
        let (margin_before, reserve_before) = (self.margin_vault.amount, self.reserve_vault.amount);

        self.transfer(
            self.margin_vault.to_account_info(),
            self.reserve_vault.to_account_info(),
            self.trader_margin.to_account_info(),
            seeds,
            amount,
        )?;

        self.trader_margin.balance = self
            .trader_margin
            .balance
            .checked_sub(amount)
            .ok_or(ErrorCode::MathOverflow)?;
        self.reserve.balance = self
            .reserve
            .balance
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverflow)?;
        self.check_vaults_moved(margin_before, reserve_before, amount, false)
    }

    fn transfer(
        &self,
        from: AccountInfo<'info>,
        to: AccountInfo<'info>,
        authority: AccountInfo<'info>,
        seeds: &[&[u8]],
        amount: u64,
    ) -> Result<()> {
        let signer_seeds = &[seeds];
        let cpi_context = CpiContext::new(
            self.token_program.key(),
            TransferChecked {
                from,
                mint: self.settlement_mint.to_account_info(),
                to,
                authority,
            },
        )
        .with_signer(signer_seeds);
        transfer_checked(cpi_context, amount, self.settlement_mint.decimals)
    }

    fn check_vaults_moved(
        &mut self,
        margin_before: u64,
        reserve_before: u64,
        amount: u64,
        to_trader: bool,
    ) -> Result<()> {
        self.margin_vault.reload()?;
        self.reserve_vault.reload()?;
        let (margin_after, reserve_after) = (self.margin_vault.amount, self.reserve_vault.amount);
        let moved = if to_trader {
            (
                margin_after.checked_sub(margin_before),
                reserve_before.checked_sub(reserve_after),
            )
        } else {
            (
                margin_before.checked_sub(margin_after),
                reserve_after.checked_sub(reserve_before),
            )
        };
        require!(
            moved == (Some(amount), Some(amount)),
            ErrorCode::MirrorMismatch
        );
        Ok(())
    }
}
