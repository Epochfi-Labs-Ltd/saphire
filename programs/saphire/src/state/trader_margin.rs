use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct TraderMargin {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub vault: Pubkey,
    pub balance: u64,
    pub locked: u64,
    pub open_positions: u32,
    pub bump: u8,
}

impl TraderMargin {
    pub fn free(&self) -> u64 {
        self.balance.saturating_sub(self.locked)
    }
}
