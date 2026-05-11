use anchor_lang::prelude::*;

#[error_code]
pub enum MandateError {
    #[msg("Basis-point value exceeds 100% (10_000 bps)")]
    BpsOutOfRange,

    #[msg("Leverage ratio must be >= 10_000 bps (1x); max is 100_000 bps (10x)")]
    LeverageOutOfRange,

    #[msg("Leverage requested but Mandate disallows leverage")]
    LeverageNotAllowed,

    #[msg("Empty allowedAdapters / allowedTokens not permitted")]
    EmptyWhitelist,

    #[msg("Whitelist exceeds maximum bounded length")]
    WhitelistOverflow,

    #[msg("Duplicate entry in whitelist")]
    DuplicateEntry,

    #[msg("Adapter not in Mandate.allowedAdapters")]
    AdapterDenied,

    #[msg("Token not in Mandate.allowedTokens")]
    TokenDenied,

    #[msg("Bridge not in Mandate.allowedBridges")]
    BridgeDenied,

    #[msg("Satellite chain (CCTP domain) not in Mandate.allowedSatelliteChains")]
    SatelliteChainDenied,

    #[msg("Allocation exceeds maxSingleExposure bps")]
    AllocationExceedsSingleExposure,

    #[msg("Token allocation exceeds maxAllocationPerToken bps")]
    AllocationExceedsTokenCap,

    #[msg("Cross-chain allocation exceeds crossChainAllocation bps")]
    AllocationExceedsCrossChain,

    #[msg("Drawdown exceeds maxDrawdown bps")]
    DrawdownExceeded,

    #[msg("Idle USDC below minIdleRatio bps")]
    BelowMinIdle,

    #[msg("Concurrent positions exceeds maxConcurrentPositions")]
    TooManyPositions,

    #[msg("Grace period must be > 0")]
    GracePeriodInvalid,

    #[msg("Massive-withdraw threshold must be in (0, 10_000] bps")]
    MassiveWithdrawThresholdInvalid,

    #[msg("Manager min-stake must be in [0, 10_000] bps")]
    MinStakeInvalid,

    #[msg("Mandate is immutable post-init — no field may be modified")]
    MandateImmutable,

    #[msg("Arithmetic overflow")]
    MathOverflow,
}
