use anchor_lang::prelude::*;

#[error_code]
#[derive(PartialEq, Eq)]
pub enum SharesError {
    #[msg("Arithmetic overflow")]
    MathOverflow,

    #[msg("Cannot mint zero shares for a non-zero deposit")]
    ZeroSharesMinted,

    #[msg("First deposit must be >= MIN_FIRST_DEPOSIT (100 USDC)")]
    FirstDepositTooSmall,

    #[msg("Cannot deposit zero")]
    ZeroDeposit,

    #[msg("Cannot withdraw zero shares")]
    ZeroWithdraw,

    #[msg("Withdraw exceeds total share supply")]
    WithdrawExceedsSupply,

    #[msg("Insufficient assets to honor share burn")]
    InsufficientAssets,

    #[msg("Caller is not the configured Vault authority for this pool")]
    UnauthorizedCaller,

    #[msg("Sync would result in NAV per share decreasing by more than tolerated")]
    NavDecreaseExceedsTolerance,

    #[msg("Yield pool would underflow")]
    YieldUnderflow,

    #[msg("Principal pool would underflow")]
    PrincipalUnderflow,
}
