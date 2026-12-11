use crate::error::ErrorCode;
use crate::events::PositionOpened;
use crate::state::{
    Config, Market, MarketStatus, Origin, Position, PositionStatus, Quote, Reserve, TraderMargin,
};
use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};
use fra_math::{Fra, FraMathError, OpenParams};

pub fn math_error(_: FraMathError) -> Error {
    ErrorCode::MathOverflow.into()
}

pub fn require_open_for_trading(
    config: &Config,
    market: &Market,
) -> Result<()> {
    require!(!config.paused, ErrorCode::ProgramPaused);
    require!(
        market.status == MarketStatus::Active,
        ErrorCode::MarketHalted
    );
    Ok(())
}

pub fn require_fresh_quote(
    quote: &Quote,
    market: &Market,
    now: i64,
) -> Result<()> {
    let age = now
        .checked_sub(quote.published_at)
        .ok_or(ErrorCode::MathOverflow)?;
    require!(
        quote.published_at > 0 && age <= i64::from(market.quote_validity_secs),
        ErrorCode::QuoteStale
    );
    Ok(())
}

pub fn fra_quote(quote: &Quote) -> fra_math::Quote {
    fra_math::Quote {
        fixed_mid: quote.fixed_mid,
        half_spread_bps: quote.half_spread_bps,
    }
}

pub fn require_notional_in_bounds(
    notional: u64,
    min_notional: u64,
    max_notional: u64,
) -> Result<()> {
    require!(
        (min_notional..=max_notional).contains(&notional),
        ErrorCode::NotionalOutOfBounds
    );
    Ok(())
}

pub struct OpenCore<'a, 'info> {
    pub market: &'a mut Account<'info, Market>,
    pub reserve: &'a mut Account<'info, Reserve>,
    pub trader_margin: &'a mut Account<'info, TraderMargin>,
    pub position: &'a mut Account<'info, Position>,
}

impl OpenCore<'_, '_> {
    pub fn open(
        self,
        fra: Fra,
        origin: Origin,
        now: i64,
        bump: u8,
    ) -> Result<()> {
        let open_interest = self
            .market
            .open_interest
            .checked_add(fra.notional)
            .ok_or(ErrorCode::MathOverflow)?;
        require!(
            open_interest <= self.market.open_interest_cap,
            ErrorCode::OpenInterestCap
        );

        let amounts = fra
            .open_amounts(OpenParams {
                initial_margin_bps: self.market.initial_margin_bps,
                operator_commit_bps: self.market.operator_commit_bps,
                protocol_fee_bps: 0,
            })
            .map_err(math_error)?;
        require!(
            self.trader_margin.free() >= amounts.lock,
            ErrorCode::InsufficientFreeMargin
        );
        let reserve_free = self
            .reserve
            .balance
            .checked_sub(self.reserve.committed)
            .ok_or(ErrorCode::MathOverflow)?;
        require!(
            reserve_free >= amounts.commit,
            ErrorCode::InsufficientReserve
        );

        // TODO(#52): charge the protocol fee from margin_vault to fee_vault.
        self.trader_margin.locked += amounts.lock;
        self.trader_margin.open_positions = self
            .trader_margin
            .open_positions
            .checked_add(1)
            .ok_or(ErrorCode::MathOverflow)?;
        self.reserve.committed += amounts.commit;

        let nonce = self.market.position_count;
        self.market.position_count = nonce.checked_add(1).ok_or(ErrorCode::MathOverflow)?;
        self.market.open_interest = open_interest;

        let market = self.market.key();
        let trader = self.trader_margin.trader;
        self.position.set_inner(Position {
            market,
            trader,
            nonce,
            side: fra.side.into(),
            notional: fra.notional,
            fixed_rate: fra.fixed_rate,
            trade_date: now,
            period_start: fra.period_start,
            period_end: fra.period_end,
            day_count_days: fra.days,
            locked_margin: amounts.lock,
            committed_reserve: amounts.commit,
            fee_paid: 0,
            origin,
            status: PositionStatus::Open,
            settled_amount: 0,
            settled_at: 0,
            bump,
        });

        emit!(PositionOpened {
            market,
            trader,
            position: self.position.key(),
            nonce,
            side: fra.side.into(),
            notional: fra.notional,
            fixed_rate: fra.fixed_rate,
            period_start: fra.period_start,
            period_end: fra.period_end,
            locked_margin: amounts.lock,
            committed_reserve: amounts.commit,
            origin,
        });
        Ok(())
    }
}

pub fn release_position(
    market: &mut Market,
    reserve: &mut Reserve,
    trader_margin: &mut TraderMargin,
    position: &Position,
) -> Result<()> {
    trader_margin.locked = trader_margin
        .locked
        .checked_sub(position.locked_margin)
        .ok_or(ErrorCode::MathOverflow)?;
    trader_margin.open_positions = trader_margin
        .open_positions
        .checked_sub(1)
        .ok_or(ErrorCode::MathOverflow)?;
    reserve.committed = reserve
        .committed
        .checked_sub(position.committed_reserve)
        .ok_or(ErrorCode::MathOverflow)?;
    market.open_interest = market
        .open_interest
        .checked_sub(position.notional)
        .ok_or(ErrorCode::MathOverflow)?;
    Ok(())
}

pub struct Payout<'a, 'info> {
    pub reserve: &'a mut Account<'info, Reserve>,
    pub reserve_vault: &'a mut InterfaceAccount<'info, TokenAccount>,
    pub trader_margin: &'a mut Account<'info, TraderMargin>,
    pub margin_vault: &'a mut InterfaceAccount<'info, TokenAccount>,
    pub settlement_mint: &'a InterfaceAccount<'info, Mint>,
    pub token_program: &'a Interface<'info, TokenInterface>,
}

impl<'info> Payout<'_, 'info> {
    pub fn pay(
        mut self,
        net: i128,
    ) -> Result<i64> {
        let settled_amount = i64::try_from(net).map_err(|_| ErrorCode::MathOverflow)?;
        let amount = u64::try_from(net.unsigned_abs()).map_err(|_| ErrorCode::MathOverflow)?;
        if net > 0 {
            self.pay_trader(amount)?;
        } else if net < 0 {
            self.pay_reserve(amount)?;
        }
        Ok(settled_amount)
    }

    fn pay_trader(
        &mut self,
        amount: u64,
    ) -> Result<()> {
        let market = self.reserve.market;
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
