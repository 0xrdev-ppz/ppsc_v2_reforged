// Anchor's macros expand to `cfg(custom-heap)`, `cfg(custom-panic)`,
// `cfg(anchor-debug)`, and `cfg(target_os = "solana")`. These are valid on
// the SBF target but unknown to host rustc, which emits `unexpected_cfgs`
// warnings during `cargo test`. CI runs clippy with `-D warnings`, so we
// suppress at the crate root.
#![allow(unexpected_cfgs)]
// Anchor 0.31's `#[program]` expansion still calls the deprecated
// `AccountInfo::realloc`. Until anchor-lang migrates to `resize()`,
// suppress the crate-wide deprecation warning so CI stays green.
#![allow(deprecated)]

//! Pool Party v2 — Mandate program.
//!
//! Per-pool immutable rulebook. Set at creation, never modified
//! (CLAUDE.md §3 #1). All non-init instructions are pure validators that
//! other Pool Party programs invoke by deserializing the Mandate account
//! and calling its impl methods directly — no CPI overhead per check.
//!
//! See `smart-contracts.md` §3.3 (Factory mandate parameters) and §3.8
//! (Mandate spec) for the authoritative spec.

use anchor_lang::prelude::*;

pub mod errors;
pub mod instructions;
pub mod state;

pub use errors::*;
pub use instructions::*;
pub use state::*;

// Placeholder program ID. Run `anchor build && anchor keys sync` once after
// cloning to populate the real keypair-derived ID; this string is the Anchor
// template default and is overwritten by `keys sync`.
declare_id!("C3Ump8dHQViSL6fPajFK7ARXF9MYTx7mAfsTFc2B98uN");

#[program]
pub mod mandate {
    use super::*;

    /// Initialize a new immutable Mandate for `pool_id`. One-shot — the PDA
    /// at `[MANDATE_SEED, pool_id]` is `init` (not `init_if_needed`), so a
    /// second call collides and reverts.
    pub fn initialize(
        ctx: Context<InitializeMandate>,
        pool_id: u64,
        args: MandateInitArgs,
    ) -> Result<()> {
        instructions::initialize::handler(ctx, pool_id, args)
    }
}

// -----------------------------------------------------------------
// Unit tests — pure-Rust, no validator. Run with `cargo test -p mandate`.
// Integration tests via Anchor live under `packages/solana/tests/`.
// -----------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn sample_args() -> MandateInitArgs {
        let adapter = Pubkey::new_unique();
        let token = Pubkey::new_unique();
        MandateInitArgs {
            allowed_adapters: vec![adapter],
            allowed_tokens: vec![token],
            max_single_exposure_bps: 3000,
            max_allocation_per_token_bps: 4000,
            max_drawdown_bps: 1500,
            min_idle_ratio_bps: 1000,
            allow_leverage: true,
            max_leverage_ratio_bps: 30_000,
            manager_min_stake_bps: 500,
            massive_withdraw_threshold_bps: 5000,
            grace_period_seconds: 7 * 24 * 60 * 60,
            max_concurrent_positions: 50,
            cross_chain_allocation_bps: 5000,
            allowed_satellite_chains: vec![3], // Arbitrum
            allowed_bridges: vec![Pubkey::new_unique()],
            execution_levels: vec![ExecutionLevel { adapter, level: 1 }],
            withdrawal_rate_limit_bps: 2000,
            oracle_config: Pubkey::new_unique(),
        }
    }

    fn build(args: MandateInitArgs) -> Mandate {
        Mandate {
            bump: 255,
            pool_id: 1,
            authority: Pubkey::default(),
            initialized_at: 0,
            allowed_adapters: args.allowed_adapters,
            allowed_tokens: args.allowed_tokens,
            max_single_exposure_bps: args.max_single_exposure_bps,
            max_allocation_per_token_bps: args.max_allocation_per_token_bps,
            max_drawdown_bps: args.max_drawdown_bps,
            min_idle_ratio_bps: args.min_idle_ratio_bps,
            allow_leverage: args.allow_leverage,
            max_leverage_ratio_bps: args.max_leverage_ratio_bps,
            manager_min_stake_bps: args.manager_min_stake_bps,
            massive_withdraw_threshold_bps: args.massive_withdraw_threshold_bps,
            grace_period_seconds: args.grace_period_seconds,
            max_concurrent_positions: args.max_concurrent_positions,
            cross_chain_allocation_bps: args.cross_chain_allocation_bps,
            allowed_satellite_chains: args.allowed_satellite_chains,
            allowed_bridges: args.allowed_bridges,
            execution_levels: args.execution_levels,
            withdrawal_rate_limit_bps: args.withdrawal_rate_limit_bps,
            oracle_config: args.oracle_config,
            _reserved: [0u8; 256],
        }
    }

    #[test]
    fn sample_args_validate_ok() {
        sample_args().validate().unwrap();
    }

    #[test]
    fn empty_whitelist_rejected() {
        let mut args = sample_args();
        args.allowed_adapters.clear();
        assert_eq!(
            args.validate().unwrap_err(),
            MandateError::EmptyWhitelist.into()
        );
    }

    #[test]
    fn duplicate_adapter_rejected() {
        let mut args = sample_args();
        args.allowed_adapters
            .push(args.allowed_adapters[0]);
        assert_eq!(
            args.validate().unwrap_err(),
            MandateError::DuplicateEntry.into()
        );
    }

    #[test]
    fn bps_above_10000_rejected() {
        let mut args = sample_args();
        args.max_drawdown_bps = 10_001;
        assert_eq!(
            args.validate().unwrap_err(),
            MandateError::BpsOutOfRange.into()
        );
    }

    #[test]
    fn leverage_disallowed_must_be_1x() {
        let mut args = sample_args();
        args.allow_leverage = false;
        args.max_leverage_ratio_bps = 20_000; // 2x
        assert_eq!(
            args.validate().unwrap_err(),
            MandateError::LeverageNotAllowed.into()
        );
    }

    #[test]
    fn validate_leverage_no_leverage_pool_rejects_2x() {
        let mut args = sample_args();
        args.allow_leverage = false;
        args.max_leverage_ratio_bps = 10_000;
        let mandate = build(args);
        assert!(mandate.validate_leverage(20_000).is_err());
        assert!(mandate.validate_leverage(10_000).is_ok());
    }

    #[test]
    fn validate_leverage_levered_pool_accepts_within_cap() {
        let args = sample_args(); // max 3x
        let mandate = build(args);
        assert!(mandate.validate_leverage(30_000).is_ok());
        assert!(mandate.validate_leverage(30_001).is_err());
    }

    #[test]
    fn validate_adapter_rejects_unknown() {
        let mandate = build(sample_args());
        assert!(mandate.validate_adapter(&Pubkey::new_unique()).is_err());
        assert!(mandate.validate_adapter(&mandate.allowed_adapters[0]).is_ok());
    }

    #[test]
    fn check_drawdown_rejects_above_max() {
        let mandate = build(sample_args()); // max 1500
        assert!(mandate.check_drawdown(1500).is_ok());
        assert!(mandate.check_drawdown(1501).is_err());
    }

    #[test]
    fn check_idle_ratio_rejects_below_min() {
        let mandate = build(sample_args()); // min 1000
        assert!(mandate.check_idle_ratio(1000).is_ok());
        assert!(mandate.check_idle_ratio(999).is_err());
    }

    #[test]
    fn manager_withdraw_decision_unwind_at_threshold() {
        let mandate = build(sample_args()); // threshold 5000
        let d = mandate.validate_manager_withdraw(5000, 5000);
        assert_eq!(d, ManagerWithdrawDecision::Unwind);
    }

    #[test]
    fn manager_withdraw_decision_warn_below_min_stake() {
        let mandate = build(sample_args()); // min stake 500
        let d = mandate.validate_manager_withdraw(100, 499);
        assert_eq!(d, ManagerWithdrawDecision::Warn);
    }

    #[test]
    fn manager_withdraw_decision_allow_when_safe() {
        let mandate = build(sample_args());
        let d = mandate.validate_manager_withdraw(100, 1000);
        assert_eq!(d, ManagerWithdrawDecision::Allow);
    }

    #[test]
    fn execution_level_defaults_to_1_for_unlisted() {
        let mandate = build(sample_args());
        let unknown = Pubkey::new_unique();
        assert_eq!(mandate.execution_level_for(&unknown), 1);
    }

    #[test]
    fn execution_level_returns_listed_value() {
        let mut args = sample_args();
        let listed = args.allowed_adapters[0];
        args.execution_levels = vec![ExecutionLevel { adapter: listed, level: 2 }];
        let mandate = build(args);
        assert_eq!(mandate.execution_level_for(&listed), 2);
    }
}
