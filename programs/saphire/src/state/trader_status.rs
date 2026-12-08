use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Trader {
    pub is_allowed: bool,
    pub bump: u8,
}
