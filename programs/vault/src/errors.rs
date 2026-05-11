use anchor_lang::prelude::*;

#[error_code]
#[derive(PartialEq, Eq)]
pub enum VaultError {
    #[msg("Arithmetic overflow")]
    MathOverflow,

    #[msg("Arithmetic underflow")]
    MathUnderflow,

    #[msg("Cannot deposit zero")]
    ZeroDeposit,

    #[msg("Cannot withdraw zero")]
    ZeroWithdraw,

    #[msg("Insufficient idle balance in vault")]
    InsufficientIdleBalance,

    #[msg("Withdrawal exceeds 24h rolling rate limit — request was queued")]
    RateLimitExceeded,

    #[msg("Withdrawal exceeds per-user 1h velocity cap (50% of own balance) — request was queued")]
    VelocityExceeded,

    #[msg("Withdrawal queue is full; back-pressure engaged")]
    QueueFull,

    #[msg("Withdrawal queue is empty")]
    QueueEmpty,

    #[msg("Caller is not the configured manager for this vault")]
    UnauthorizedManager,

    #[msg("Caller is not the configured router/authority for this vault")]
    UnauthorizedAuthority,

    #[msg("Manager approval cap exceeded — bounded approvals only")]
    ApprovalCapExceeded,

    #[msg("Emergency timelock has not yet expired")]
    EmergencyTimelockActive,

    #[msg("Emergency was never initiated")]
    EmergencyNotInitiated,

    #[msg("Operations paused: deposits not accepted")]
    DepositsPaused,

    #[msg("Operations paused: only emergency withdrawals allowed")]
    WithdrawalsPaused,

    #[msg("Window entry counter overflowed (very high withdrawal frequency)")]
    WindowEntryOverflow,

    #[msg("Total share supply is zero; cannot compute user balance")]
    EmptyShareSupply,

    #[msg("Velocity-state account is for a different (vault, user) pair")]
    VelocityStateMismatch,
}
