use anchor_lang::prelude::*;

use crate::queue::WithdrawalQueue;
use crate::rolling_window::RollingWindow;
use crate::velocity::VelocityState;

pub const VAULT_SEED: &[u8] = b"vault";
pub const VAULT_USDC_SEED: &[u8] = b"vault-usdc";
pub const VAULT_WINDOW_SEED: &[u8] = b"vault-window";
pub const VAULT_QUEUE_SEED: &[u8] = b"vault-queue";
pub const USER_VELOCITY_SEED: &[u8] = b"user-velocity";

/// Pause level — spec §8.1. `u8` for compact storage; values are
/// canonical and add-only.
#[repr(u8)]
#[derive(
    AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, PartialEq, Eq, Debug,
)]
pub enum PauseLevel {
    None = 0,
    DepositsOnly = 1,
    AdapterGranular = 2,
    GuardianPause = 3,
    WithdrawalOnly = 4,
}

impl Default for PauseLevel {
    fn default() -> Self {
        Self::None
    }
}

/// Main vault state. PDA seeds: `[VAULT_SEED, pool_id.to_le_bytes()]`.
///
/// The `manager`, `base_asset`, `mandate`, and `shares_state` fields are
/// set once at init and never updated — they form the immutable identity
/// of the vault (CLAUDE.md §3 #1).
///
/// The USDC token account at `usdc_vault` is owned by the vault PDA itself
/// (i.e., the vault PDA is the SPL `owner`). Bounded approvals (CLAUDE.md
/// §3 #6) flow out via SPL delegate.
#[account]
#[derive(InitSpace)]
pub struct Vault {
    pub bump: u8,
    pub pool_id: u64,

    /// Manager PDA. Recorded for has_one checks on approve/revoke.
    pub manager: Pubkey,
    /// USDC mint. Immutable.
    pub base_asset: Pubkey,
    /// PDA-owned USDC token account holding idle USDC.
    pub usdc_vault: Pubkey,
    /// Mandate PDA — owned by the mandate program.
    pub mandate: Pubkey,
    /// Shares-Manager state PDA — owned by the shares program.
    pub shares_state: Pubkey,

    /// Hub (Solana primary) vs satellite (EVM-side proxy). Hub is true here.
    pub is_hub: bool,

    /// Lifetime gross deposits, never decremented. Used (with
    /// `total_withdrawn_cumulative`) to derive net principal idle for rate-
    /// limit purposes when external TVL is not provided.
    pub total_deposited_cumulative: u64,
    /// Lifetime gross withdrawals.
    pub total_withdrawn_cumulative: u64,

    /// Sum of currently-active bounded delegate approvals from Vault to
    /// Manager. Always tracked so revoke is exact and over-approval is
    /// caught.
    pub current_approval: u64,

    /// Unix timestamp when the emergency timelock started. Zero if no
    /// emergency is pending.
    pub emergency_initiated_at: i64,

    pub pause_level: PauseLevel,

    /// Solana equivalent of EVM's `uint256[50] __gap`.
    pub _reserved: [u8; 256],
}

/// 24h rolling-window state, split into its own PDA because the ring
/// buffer is ~4KB on its own.
///
/// PDA seeds: `[VAULT_WINDOW_SEED, pool_id.to_le_bytes()]`.
#[account]
#[derive(InitSpace)]
pub struct VaultWindow {
    pub bump: u8,
    pub vault: Pubkey,
    pub window: RollingWindow,
}

/// FIFO withdrawal queue, split into its own PDA because the entry array
/// is ~3KB.
///
/// PDA seeds: `[VAULT_QUEUE_SEED, pool_id.to_le_bytes()]`.
#[account]
#[derive(InitSpace)]
pub struct VaultQueue {
    pub bump: u8,
    pub vault: Pubkey,
    pub queue: WithdrawalQueue,
}

/// Per-(vault, user) velocity-window state. Small (~50 bytes); one PDA
/// per user. Initialized once per user via `initialize_user_velocity`
/// before that user's first `withdraw_to` call.
///
/// PDA seeds: `[USER_VELOCITY_SEED, pool_id.to_le_bytes(), user.as_ref()]`.
#[account]
#[derive(InitSpace)]
pub struct UserVelocity {
    pub bump: u8,
    pub vault: Pubkey,
    pub user: Pubkey,
    pub state: VelocityState,
    pub _reserved: [u8; 64],
}
