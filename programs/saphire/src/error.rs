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
}
