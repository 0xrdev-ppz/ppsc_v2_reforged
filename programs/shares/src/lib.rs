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

//! Pool Party v2 — Shares Manager program.
//!
//! Pure-math share accounting. Owns one [`state::SharesState`] PDA per pool.
//! The Vault PDA (set at init, immutable thereafter) is the sole mutating
//! authority. Every per-handler bps and arithmetic invariant is unit-tested
//! in [`math`] before the handler is allowed to mutate state.
//!
//! Per `documents/smart-contracts.md` §3.6 and `documents/plans/solana-master-vault-phases.md`
//! Phase 1 step 2.

use anchor_lang::prelude::*;

pub mod errors;
pub mod instructions;
pub mod math;
pub mod state;

pub use errors::*;
pub use instructions::*;
pub use state::*;

// Placeholder program ID. Run `anchor build && anchor keys sync` once after
// cloning to populate the real keypair-derived ID; this string is taken from
// an Anchor counter-example tutorial and is overwritten by `keys sync`.
declare_id!("9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin");

#[program]
pub mod shares {
    use super::*;

    pub fn initialize(
        ctx: Context<InitializeShares>,
        pool_id: u64,
        vault: Pubkey,
    ) -> Result<()> {
        instructions::initialize::handler(ctx, pool_id, vault)
    }

    pub fn apply_deposit(
        ctx: Context<ApplyDeposit>,
        pool_id: u64,
        amount: u64,
    ) -> Result<ApplyDepositResult> {
        instructions::apply_deposit::handler(ctx, pool_id, amount)
    }

    pub fn apply_withdraw(
        ctx: Context<ApplyWithdraw>,
        pool_id: u64,
        shares: u64,
    ) -> Result<ApplyWithdrawResult> {
        instructions::apply_withdraw::handler(ctx, pool_id, shares)
    }

    pub fn sync_yield(
        ctx: Context<SyncYield>,
        pool_id: u64,
        new_total_assets: u64,
    ) -> Result<()> {
        instructions::sync_yield::handler(ctx, pool_id, new_total_assets)
    }
}
