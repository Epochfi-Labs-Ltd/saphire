use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Reserve {
    pub market: Pubkey, 
    pub vault: Pubkey, 
    pub balance: u64, 
    pub committed: u64, 
    pub bump: u8
}