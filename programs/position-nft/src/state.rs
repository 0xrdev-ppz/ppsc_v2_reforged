use anchor_lang::prelude::*;

/// PDA seed prefix for [`PositionData`].
pub const POSITION_DATA_SEED: &[u8] = b"position-data";

/// PDA seed prefix for the Metaplex Core Asset account address.
/// Deriving the Asset address means investor + pool_id uniquely
/// identifies an existing Position — no off-chain registry needed
/// to look up "does this investor have a position in this pool?".
pub const POSITION_ASSET_SEED: &[u8] = b"position-asset";

// Metaplex Core program ID (`CoREENxT6tW1HoK8ypY1SxRMZTcVPm7R94rH4PZNhX7d`)
// is intentionally not declared here in Phase 1. The mpl-core CPI is
// deferred to Phase 1.5 — see `crate::core_asset`. When that lands, the
// constant moves back here and the `PositionData.asset` field gets
// populated with the derived Asset PDA instead of `Pubkey::default()`.

/// Per-investor, per-pool position bookkeeping. Kept in a PDA the
/// PositionNft program owns. The Metaplex Core Asset (the wallet-
/// visible NFT) references this for proof of balance even if the
/// Vault is compromised (CLAUDE.md §3 #9, spec §3.5).
///
/// PDA seeds: `[POSITION_DATA_SEED, pool_id.to_le_bytes(), investor.as_ref()]`
#[account]
#[derive(InitSpace)]
pub struct PositionData {
    pub bump: u8,

    /// Pool identifier. Set at init, immutable.
    pub pool_id: u64,

    /// The Vault PDA that owns mutating authority for this pool.
    /// Set at init, immutable. `has_one` enforces every mutating
    /// instruction requires the configured Vault as signer.
    pub vault: Pubkey,

    /// Wallet that owns the corresponding Metaplex Core Asset.
    /// Set at init, immutable.
    pub investor: Pubkey,

    /// Address of the corresponding Metaplex Core Asset, derived from
    /// [`POSITION_ASSET_SEED`] + pool_id + investor. In Phase 1 this is
    /// always `Pubkey::default()`; Phase 1.5 will compute the real PDA
    /// when the mpl-core CPI is wired in (see `crate::core_asset`).
    pub asset: Pubkey,

    /// Live share count attributable to this investor in this pool.
    pub shares: u64,

    /// Cumulative USDC base units the investor has deposited (gross,
    /// before any withdraw). Decremented proportionally on partial
    /// withdraws via the principal/yield split returned by Shares
    /// Manager.
    pub principal_deposited: u64,

    /// Share-value-scaled snapshot at the user's last interaction.
    /// `compute_pending_yield(shares, current_share_value, this) =
    /// pending_yield`. Updated on increment (weighted average) and
    /// on yield collection (reset to current).
    pub yield_entry_point: u64,

    /// Referrer at position creation. Display-only; the Referral
    /// contract (Phase 1.5+) is the source of truth for commissions.
    pub referrer: Pubkey,

    /// True if this position represents the pool's manager. Manager
    /// positions get a FreezeDelegate plugin so the asset cannot be
    /// transferred until grace period expires (spec §3.7).
    pub is_manager: bool,

    /// If `is_manager`: unix timestamp when the freeze can be lifted.
    /// 0 if not frozen.
    pub manager_freeze_until: i64,

    /// Unix timestamp of the most recent state change.
    pub last_interaction: i64,

    /// Unix timestamp at position creation.
    pub created_at: i64,

    /// Reserved for future fields. Solana equivalent of EVM's
    /// `uint256[50] __gap` (recommendations.md §2.7).
    pub _reserved: [u8; 256],
}
