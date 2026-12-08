use anchor_lang::prelude::*;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq, InitSpace)]
pub enum Side {
    PayFixed,
    ReceiveFixed,
}

impl From<Side> for fra_math::Side {
    fn from(side: Side) -> Self {
        match side {
            Side::PayFixed => fra_math::Side::PayFixed,
            Side::ReceiveFixed => fra_math::Side::ReceiveFixed,
        }
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq, InitSpace)]
pub enum Origin {
    Quote,
    Rfq,
    Offer,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq, InitSpace)]
pub enum PositionStatus {
    Open,
    Closed,
    Settled,
    Unwound,
}

#[account]
#[derive(InitSpace)]
pub struct Position {
    pub market: Pubkey,
    pub trader: Pubkey,
    pub nonce: u64,
    pub side: Side,
    pub notional: u64,
    pub fixed_rate: u64,
    pub trade_date: i64,
    pub period_start: i64,
    pub period_end: i64,
    pub day_count_days: u16,
    pub locked_margin: u64,
    pub committed_reserve: u64,
    pub fee_paid: u64,
    pub origin: Origin,
    pub status: PositionStatus,
    pub settled_amount: i64,
    pub settled_at: i64,
    pub bump: u8,
}

impl From<fra_math::Side> for Side {
    fn from(side: fra_math::Side) -> Self {
        match side {
            fra_math::Side::PayFixed => Side::PayFixed,
            fra_math::Side::ReceiveFixed => Side::ReceiveFixed,
        }
    }
}
