use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Quote {
    pub market: Pubkey, 
    pub fixed_mid: u64, 
    pub half_spread_bps: u16, 
    pub max_notional_at_quote: u64, 
    pub published_at: i64, 
    pub epoch: u64, 
    pub bump: u8 
}