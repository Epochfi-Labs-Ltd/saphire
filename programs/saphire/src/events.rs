use crate::state::{Origin, Side};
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

#[event]
pub struct PositionOpened {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub position: Pubkey,
    pub nonce: u64,
    pub side: Side,
    pub notional: u64,
    pub fixed_rate: u64,
    pub period_start: i64,
    pub period_end: i64,
    pub locked_margin: u64,
    pub committed_reserve: u64,
    pub origin: Origin,
}

#[event]
pub struct PositionClosed {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub position: Pubkey,
    pub close_rate: u64,
    pub settled_amount: i64,
    pub settled_at: i64,
}

#[event]
pub struct PositionSettled {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub position: Pubkey,
    pub fixing_rate: u64,
    pub settled_amount: i64,
    pub settled_at: i64,
}

#[event]
pub struct PositionUnwound {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub position: Pubkey,
    pub settled_at: i64,
}
