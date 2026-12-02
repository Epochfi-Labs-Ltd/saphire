use anchor_lang::prelude::*;

#[event]
pub struct MarginDeposited {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub amount: u64,
    pub balance: u64,
}

#[event]
pub struct MarginWithdrawn {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub amount: u64,
    pub balance: u64,
}
