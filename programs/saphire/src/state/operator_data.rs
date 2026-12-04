use anchor_lang::prelude::*;

#[account]
#[derive(InitSpace)]
pub struct OperatorData {
    pub active: bool,
    pub bump: u8,
    pub operator: Pubkey,
}
