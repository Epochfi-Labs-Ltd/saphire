use crate::error::ErrorCode;
use crate::state::{Config, CreateMarketParams, Market, MarketStatus, OperatorData, Reserve};
use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{Mint, TokenAccount, TokenInterface},
};

#[derive(Accounts)]
#[instruction(params: CreateMarketParams)]
pub struct CreateMarket<'info> {
    #[account(mut)]
    pub operator: Signer<'info>,
    #[account(
        seeds = [b"operator", operator.key().as_ref()],
        bump
    )]
    /// CHECK: deserialized as OperatorData and checked active in the handler.
    pub operator_pda: UncheckedAccount<'info>,
    #[account(
        seeds = [b"config"],
        bump = config.bump
    )]
    pub config: Account<'info, Config>,
    pub settlement_mint: InterfaceAccount<'info, Mint>,
    #[account(
        init,
        payer = operator,
        space = Market::DISCRIMINATOR.len() + Market::INIT_SPACE,
        seeds = [b"market".as_ref(), &params.benchmark_id.to_le_bytes() , settlement_mint.key().as_ref(), &params.start_offset_months.to_le_bytes(), &params.tenor_months.to_le_bytes()],
        bump
    )]
    pub market: Account<'info, Market>,
    #[account(
        init,
        payer = operator,
        seeds = [b"reserve", market.key().as_ref()],
        space = Reserve::DISCRIMINATOR.len() + Reserve::INIT_SPACE,
        bump
    )]
    pub reserve: Account<'info, Reserve>,
    #[account(
        init,
        payer = operator,
        associated_token::mint = settlement_mint,
        associated_token::authority = reserve,
        associated_token::token_program = token_program
    )]
    pub reserve_vault: InterfaceAccount<'info, TokenAccount>,
    pub system_program: Program<'info, System>,
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

impl<'info> CreateMarket<'info> {
    pub fn create_market(
        &mut self,
        params: CreateMarketParams,
        program_id: Pubkey,
        bumps: CreateMarketBumps,
    ) -> Result<()> {
        let operator_info = self.operator_pda.to_account_info();

        require!(
            *operator_info.owner == program_id && !operator_info.data_is_empty(),
            ErrorCode::OperatorNotRegistered
        );

        let operator_data = self.operator_pda.try_borrow_data()?;

        let operator_pda = OperatorData::try_deserialize(&mut &operator_data[..])
            .map_err(|_| error!(ErrorCode::OperatorNotRegistered))?;

        require!(operator_pda.active, ErrorCode::OperatorInactive);

        // skip market exist check as we are supporting only a single market
        require!(
            params.initial_margin_bps > 0 && params.operator_commit_bps > 0,
            ErrorCode::InvalidParams
        );
        require!(
            params.max_notional > params.min_notional,
            ErrorCode::InvalidParams
        );

        self.market.set_inner(Market {
            operator: self.operator.key(),
            keeper: params.keeper,
            benchmark_id: params.benchmark_id,
            settlement_mint: self.settlement_mint.key(),
            start_offset_months: params.start_offset_months,
            tenor_months: params.tenor_months,
            day_count_basis: params.day_count_basis,
            business_day_convention: params.business_day_convention,
            initial_margin_bps: params.initial_margin_bps,
            operator_commit_bps: params.operator_commit_bps,
            min_notional: params.min_notional,
            max_notional: params.max_notional,
            open_interest_cap: params.open_interest_cap,
            open_interest: 0,
            quote_validity_secs: params.quote_validity_secs,
            fixing_grace_days: params.fixing_grace_days,
            early_close_fee_bps: params.early_close_fee_bps,
            max_half_spread_bps: params.max_half_spread_bps,
            status: MarketStatus::Active,
            position_count: 0,
            index_start_date: params.index_start_date,
            bump: bumps.market,
        });

        self.reserve.set_inner(Reserve {
            market: self.market.key(),
            vault: self.reserve_vault.key(),
            balance: 0,
            committed: 0,
            bump: bumps.reserve,
        });

        Ok(())
    }
}
