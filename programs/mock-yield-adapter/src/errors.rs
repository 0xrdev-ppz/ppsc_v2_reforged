use anchor_lang::prelude::*;

#[error_code]
#[derive(PartialEq, Eq)]
pub enum AdapterError {
    #[msg("Caller is not the configured manager for this adapter")]
    UnauthorizedManager,

    #[msg("Zero amount not allowed")]
    ZeroAmount,

    #[msg("Math overflow")]
    MathOverflow,

    #[msg("Adapter token vault mint does not match adapter state")]
    MintMismatch,
}
