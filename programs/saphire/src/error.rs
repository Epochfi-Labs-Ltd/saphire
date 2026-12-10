use anchor_lang::prelude::*;

#[error_code]
pub enum ErrorCode {
    #[msg("Custom error message")]
    CustomError,
    #[msg("Invalid instruction params")]
    InvalidParams,
    #[msg("Unauthorized access")]
    UnauthorizedAccess,
    #[msg("Signer is not the trader that owns this account")]
    NotTrader,
    #[msg("Token account mint does not match the settlement mint")]
    WrongMint,
    #[msg("Vault token balance moved by a different amount than the recorded balance")]
    MirrorMismatch,
    #[msg("Amount exceeds free margin (balance minus locked)")]
    InsufficientFreeMargin,
    #[msg("Arithmetic overflow")]
    MathOverflow,
    #[msg("Invalid Admin")]
    InvalidAdminKey,
    #[msg("Operator already deactivated")]
    OperatorAlreadyDeactivated,
    #[msg("Operator inactive")]
    OperatorInactive,
    #[msg("Operator not registered")]
    OperatorNotRegistered,
    #[msg("Not an Operator")]
    NotOperator,
    #[msg("Insufficient balance for funding")]
    InsufficientBalanceForFunding,
    #[msg("Insufficient withdrawable balance ")]
    InsufficientWithdrawable,
    #[msg("Already suspended")]
    AlreadySuspended,
    #[msg("Program is paused")]
    ProgramPaused,
    #[msg("Market is not active")]
    MarketHalted,
    #[msg("Quote is unpublished or older than the market's validity window")]
    QuoteStale,
    #[msg("Notional is outside the market or quote bounds")]
    NotionalOutOfBounds,
    #[msg("Open interest would exceed the market cap")]
    OpenInterestCap,
    #[msg("Reserve free balance cannot cover the operator commit")]
    InsufficientReserve,
    #[msg("Deal has expired")]
    OfferExpired,
    #[msg("Deal period has already started")]
    PeriodStarted,
    #[msg("Deal period does not match the market's offset and tenor")]
    BadPeriod,
    #[msg("Position is not open")]
    NotOpen,
    #[msg("Period has ended: settle instead of closing")]
    UseSettle,
    #[msg("Invalid market for quote")]
    InvalidMarketForQuote,
    #[msg("Spread too high")]
    SpreadTooHigh,
    #[msg("Market not active")]
    MarketNotActive,
    #[msg("Invalid notional")]
    InvalidNotional,
    #[msg("Market not halted")]
    MarketNotHalted,
    #[msg("Market already closed")]
    MarketClosed,
    #[msg("Program already paused")]
    ProgramAlreadyPaused,
    #[msg("Unauthorized admin")]
    UnauthorizedAdmin,
    #[msg("Program is activate")]
    ProgramIsActivate,
    #[msg("Rate out of range")]
    RateOutOfRange,
    #[msg("Period not ended")]
    PeriodNotEnded,
    #[msg("Fixing grace period has not elapsed")]
    GraceNotElapsed,
    #[msg("A fixing exists for this period: settle instead of unwinding")]
    FixingExists,
    #[msg("Fixing account is not the PDA for this position's period")]
    BadFixingAddress,
}
