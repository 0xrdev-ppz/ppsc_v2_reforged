use anchor_lang::prelude::*;

#[error_code]
#[derive(PartialEq, Eq)]
pub enum PositionError {
    #[msg("Arithmetic overflow")]
    MathOverflow,

    #[msg("Cannot increment position by zero shares")]
    ZeroIncrement,

    #[msg("Cannot decrement position by zero shares")]
    ZeroDecrement,

    #[msg("Decrement exceeds existing share balance")]
    DecrementExceedsBalance,

    #[msg("Principal-out exceeds principalDeposited; would underflow")]
    PrincipalUnderflow,

    #[msg("Caller is not the configured Vault authority for this pool")]
    UnauthorizedCaller,

    #[msg("Position must be fully empty before burn (shares == 0)")]
    PositionNotEmpty,

    #[msg("Manager position cannot be unfrozen before grace period expires")]
    GracePeriodActive,

    #[msg("Position already exists for this investor + pool")]
    PositionAlreadyExists,

    #[msg("Position does not exist for this investor + pool")]
    PositionNotFound,

    #[msg("Pending yield calculation underflowed (current share value < entry point)")]
    YieldBelowEntry,
}
