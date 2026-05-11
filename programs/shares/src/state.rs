use anchor_lang::prelude::*;

/// PDA seed prefix for the per-pool [`SharesState`].
pub const SHARES_SEED: &[u8] = b"shares";

/// Per-pool share-accounting state. Owned by the Shares Manager program.
/// The Vault PDA is the sole mutating authority.
///
/// PDA seeds: `[SHARES_SEED, pool_id.to_le_bytes()]`.
///
/// Spec: `documents/smart-contracts.md` §3.6 (Shares Manager).
#[account]
#[derive(InitSpace)]
pub struct SharesState {
    /// Canonical bump for the SharesState PDA.
    pub bump: u8,

    /// Pool identifier. Set at init, immutable.
    pub pool_id: u64,

    /// The Vault PDA that owns custody for this pool. Set at init,
    /// immutable. Every mutating instruction asserts the caller signer
    /// matches this pubkey.
    pub vault: Pubkey,

    /// Total share supply, including dead shares burned on first deposit.
    /// Per-investor share counts live on the Position NFT (Phase 1 step 3).
    pub total_shares: u64,

    /// Cached total assets under management (USDC base units). Equals
    /// `principal_pool + yield_pool`. Updated on every deposit, withdraw,
    /// and `sync_yield`.
    pub total_assets: u64,

    /// Cumulative principal deposited minus principal withdrawn. Never
    /// modified by yield events.
    pub principal_pool: u64,

    /// Cumulative yield accrued, gross of fees. Updated by `sync_yield`.
    pub yield_pool: u64,

    /// Dead-share supply (sent to burn on first deposit; unrecoverable).
    /// Tracked for accounting visibility — included in `total_shares`.
    pub dead_shares: u64,

    /// Highest NAV-per-share ever observed (scaled by 10^9). High-water
    /// mark for performance fees (`documents/smart-contracts.md` §3.11).
    pub high_water_mark_scaled: u64,

    /// Unix timestamp of the most recent state mutation.
    pub last_sync_at: i64,

    /// Reserved for future fields. Solana equivalent of EVM's
    /// `uint256[50] __gap` (`documents/recommendations.md` §2.7).
    pub _reserved: [u8; 256],
}

impl SharesState {
    /// True if the pool has never seen a deposit.
    pub fn is_first_deposit(&self) -> bool {
        self.total_shares == 0
    }
}
