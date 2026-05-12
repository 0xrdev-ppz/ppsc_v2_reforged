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

//! Pool Party v2 — Position NFT program.
//!
//! Per-investor position represented by a Metaplex Core Asset
//! (the wallet-visible NFT) plus a `PositionData` PDA (the structured
//! per-position bookkeeping that the Vault and Insurance Reserve read).
//!
//! Spec: `documents/smart-contracts.md` §3.5.
//!
//! Architecture rationale (`documents/plans/solana-master-vault-phases.md` §5.1):
//!
//! - **Metaplex Core** chosen over Token Metadata + pNFT and over
//!   Token-2022 + metadata extension. ~85% smaller account, native
//!   plugin system (FreezeDelegate covers the manager-NFT
//!   transfer-restriction requirement cleanly), first-class wallet
//!   support in 2026.
//! - **PositionData PDA owned by this program** (not by Vault). Per
//!   CLAUDE.md §3 #9 the Position NFT must remain valid as proof of
//!   balance even if the Vault is compromised — so the source of
//!   truth for shares lives here, not in Vault state.
//! - **Asset address is a PDA** derived from
//!   `[POSITION_ASSET_SEED, pool_id, investor]`. Address derivation =
//!   uniqueness proof; investor can hold at most one position per pool.

use anchor_lang::prelude::*;

pub mod core_asset;
pub mod errors;
pub mod instructions;
pub mod position_math;
pub mod state;

pub use errors::*;
pub use instructions::*;
pub use position_math::*;
pub use state::*;

// Placeholder program ID. Run `anchor build && anchor keys sync` once after
// cloning to populate the real keypair-derived ID; this string is taken from
// an Anchor example and is overwritten by `keys sync`.
declare_id!("EaYTFQfiyFcGYVCPthfyhHUYZrvUAncmKPyTdYYew2Xu");

#[program]
pub mod position_nft {
    use super::*;

    pub fn initialize_position(
        ctx: Context<InitializePosition>,
        pool_id: u64,
        args: InitializePositionArgs,
    ) -> Result<()> {
        instructions::initialize_position::handler(ctx, pool_id, args)
    }

    pub fn increment_position(
        ctx: Context<IncrementPosition>,
        pool_id: u64,
        new_shares: u64,
        deposit_amount: u64,
        current_share_value: u64,
    ) -> Result<()> {
        instructions::increment_position::handler(
            ctx,
            pool_id,
            new_shares,
            deposit_amount,
            current_share_value,
        )
    }

    pub fn decrement_position(
        ctx: Context<DecrementPosition>,
        pool_id: u64,
        shares_burned: u64,
        principal_out: u64,
    ) -> Result<()> {
        instructions::decrement_position::handler(ctx, pool_id, shares_burned, principal_out)
    }

    pub fn burn_position(ctx: Context<BurnPosition>, pool_id: u64) -> Result<()> {
        instructions::burn_position::handler(ctx, pool_id)
    }

    pub fn collect_yield(
        ctx: Context<CollectYield>,
        pool_id: u64,
        current_share_value: u64,
    ) -> Result<u64> {
        instructions::collect_yield::handler(ctx, pool_id, current_share_value)
    }
}
