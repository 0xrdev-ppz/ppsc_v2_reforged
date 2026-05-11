//! Metaplex Core asset CPI — **deferred to Phase 1.5**.
//!
//! Why this module is a stub:
//!
//! Phase 1's Position NFT proof-of-balance requirement (CLAUDE.md §3 #9
//! — "must remain valid even if Vault is compromised") is satisfied by
//! the `PositionData` PDA owned by this program. The wallet-visible
//! Metaplex Core Asset (Phantom / Solflare display) is a UX feature, not
//! a custody requirement.
//!
//! Adding mpl-core to the dep tree pulls in `solana-pubkey 2.x` which
//! in turn pulls `crypto-common 0.2.x` which requires Rust 2024 edition.
//! That edition is unavailable in the cargo bundled with Solana / Agave
//! platform-tools (currently 1.84). The matrix that would let us mint
//! Core Assets in Phase 1 doesn't exist yet — it needs upstream
//! coordination between Anza (platform-tools), mpl-core, and Solana SDK.
//!
//! When the ecosystem catches up:
//!
//! 1. Re-add `mpl-core = "0.x"` to `Cargo.toml` (verify the chosen
//!    version doesn't pull crypto-common 0.2.x, or platform-tools has
//!    moved to Rust 1.85+).
//! 2. Restore the real CPI wrappers (see commit history pre-`<this commit>`
//!    for the prior `create_asset` / `burn_asset` / `set_freeze` bodies).
//! 3. Wire the asset/update_authority/mpl_core_program accounts back into
//!    `InitializePosition` and `BurnPosition` contexts.
//! 4. Set `PositionData.asset` from `ctx.accounts.asset.key()` instead of
//!    the current `Pubkey::default()` placeholder.

use anchor_lang::prelude::Pubkey;

/// PDA seeds for the program-owned update authority that will eventually
/// own the mpl-core Asset's update authority. Reserved here so the seed
/// scheme stays stable across the Phase 1 → Phase 1.5 transition.
pub const UPDATE_AUTHORITY_SEED: &[u8] = b"position-update-auth";

/// Derive the program-owned update-authority PDA. Used by Phase 1.5
/// when mpl-core CPI is wired in; kept available now so the
/// derivation rule is part of the public surface and doesn't
/// surprise future callers.
pub fn derive_update_authority(program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[UPDATE_AUTHORITY_SEED], program_id)
}
