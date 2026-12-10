use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Fixing { 
    pub market: Pubkey, 
    pub period_start: i64, 
    pub period_end: i64, 
    pub rate: u64, 
    pub published_at: i64, 
    pub source_hash: [u8; 32], 
    pub bump: u8 
}