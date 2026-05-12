use anchor_lang::prelude::*;

pub const ADAPTER_SEED: &[u8] = b"adapter";
pub const ADAPTER_TOKEN_VAULT_SEED: &[u8] = b"adapter-vault";

/// Per-adapter state. PDA seeds: `[ADAPTER_SEED, adapter_id.to_le_bytes()]`.
///
/// `authorized_vault` is the Vault PDA permitted to push tokens into this
/// adapter's token vault. In production this would be enforced via Mandate
/// allow-list + Manager program; the PoC pins it at init time and relies
/// on Vault PDA being the only signer authorized to spend Vault funds.
#[account]
#[derive(InitSpace)]
pub struct AdapterState {
    pub bump: u8,
    pub adapter_id: u64,
    /// Authority allowed to call `return_to_vault` and `simulate_yield`.
    pub manager: Pubkey,
    /// Vault PDA permitted to deposit into this adapter.
    pub authorized_vault: Pubkey,
    /// SPL mint custodied by this adapter (wSOL on the PoC).
    pub token_mint: Pubkey,

    /// Solana equivalent of EVM's `uint256[50] __gap`.
    pub _reserved: [u8; 128],
}
