use anchor_lang::prelude::*;
use borsh::{BorshDeserialize, BorshSerialize};

#[derive(BorshDeserialize, BorshSerialize, Clone, InitSpace)]
pub enum MarketStatus {
    Active,
    Halted,
    Closed,
}

#[account]
#[derive(InitSpace)]
pub struct Market {
    pub operator: Pubkey,
    pub keeper: Pubkey,
    pub benchmark_id: u8,
    pub settlement_mint: Pubkey,
    pub start_offset_months: u8,
    pub tenor_months: u8,
    pub day_count_basis: u16,
    pub business_day_convention: u8,
    pub initial_margin_bps: u16,
    pub operator_commit_bps: u16,
    pub min_notional: u64,
    pub max_notional: u64,
    pub open_interest_cap: u64,
    pub open_interest: u64,
    pub quote_validity_secs: u32,
    pub fixing_grace_days: u16,
    pub early_close_fee_bps: u16,
    pub max_half_spread_bps: u16,
    pub status: MarketStatus,
    pub position_count: u64,
    pub index_start_date: i64,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct CreateMarketParams {
    pub benchmark_id: u8,
    pub start_offset_months: u8,
    pub tenor_months: u8,
    pub keeper: Pubkey,
    pub day_count_basis: u16,
    pub business_day_convention: u8,
    pub initial_margin_bps: u16,
    pub operator_commit_bps: u16,
    pub min_notional: u64,
    pub max_notional: u64,
    pub open_interest_cap: u64,
    pub quote_validity_secs: u32,
    pub fixing_grace_days: u16,
    pub early_close_fee_bps: u16,
    pub max_half_spread_bps: u16,
    pub index_start_date: i64,
}
