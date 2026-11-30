use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub authority: Pubkey,
    pub protocol_fee_bps: u16,
    pub fee_vault: Pubkey,
    /// Token account, authority = Config PDA
    pub rate_ceiling: u64,
    pub paused: bool,
    pub bump: u8,
}
