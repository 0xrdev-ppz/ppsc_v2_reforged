// Anchor's macros expand to `cfg(custom-heap)`, `cfg(custom-panic)`,
// `cfg(anchor-debug)`, and `cfg(target_os = "solana")`. These are valid on
// the SBF target but unknown to host rustc, which emits `unexpected_cfgs`
// warnings during `cargo test`. CI runs clippy with `-D warnings`, so we
// suppress at the crate root.
#![allow(unexpected_cfgs)]
// Anchor 0.30's `#[program]` expansion still calls the deprecated
// `AccountInfo::realloc`. Until anchor-lang migrates to `resize()`,
// suppress the crate-wide deprecation warning so CI stays green.
#![allow(deprecated)]

//! Pool Party v2 — Liquidity Vault program.
//!
//! USDC custody for a single pool. Holds idle USDC in a PDA-owned SPL
//! token account; grants bounded SPL delegate approvals to the Manager
//! per-operation (never `u64::MAX` — CLAUDE.md §3 #6); enforces a 24h
//! rolling withdrawal rate-limit and a 1h per-user velocity cap; queues
//! withdrawals that exceed either limit for FIFO processing as the
//! rate-limit window rolls.
//!
//! Spec: `documents/smart-contracts.md` §3.4, §6.2.
//!
//! This is the math + scaffolding commit. State, account contexts, and
//! instruction handlers ship in the next commit.

use anchor_lang::prelude::*;

pub mod errors;
pub mod queue;
pub mod rolling_window;
pub mod velocity;

pub use errors::*;
pub use queue::*;
pub use rolling_window::*;
pub use velocity::*;

declare_id!("VauLtPubkeyP1aceho1der111111111111111111111");

#[program]
pub mod vault {
    // Handlers added in the next commit. Placeholder block keeps Anchor
    // happy and lets the three math modules ship their TDD-tested logic
    // independently.
    use super::*;
    pub fn _noop(_ctx: Context<Noop>) -> Result<()> {
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Noop {}
