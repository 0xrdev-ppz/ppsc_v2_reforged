#![allow(unexpected_cfgs)]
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

use anchor_lang::prelude::*;

pub mod errors;
pub mod instructions;
pub mod queue;
pub mod rolling_window;
pub mod state;
pub mod velocity;

pub use errors::*;
pub use instructions::*;
pub use queue::*;
pub use rolling_window::*;
pub use state::*;
pub use velocity::*;

declare_id!("7gg9rFKhmbSirtwZqz8LtYvfMiZdMHsW7cnttPzhRRrc");

#[program]
pub mod vault {
    use super::*;

    pub fn initialize(
        ctx: Context<InitializeVault>,
        pool_id: u64,
        is_hub: bool,
        manager: Pubkey,
        mandate: Pubkey,
        shares_state: Pubkey,
    ) -> Result<()> {
        instructions::initialize::handler(ctx, pool_id, is_hub, manager, mandate, shares_state)
    }

    /// Second step of pool init — creates the VaultWindow PDA (24h rolling
    /// rate-limit state). Run after `initialize`. Split out to keep each
    /// instruction's SBF stack frame under 4 KB.
    pub fn initialize_window(
        ctx: Context<InitializeWindow>,
        pool_id: u64,
    ) -> Result<()> {
        instructions::initialize::initialize_window_handler(ctx, pool_id)
    }

    /// Third step of pool init — creates the VaultQueue PDA (FIFO withdrawal
    /// queue). Run after `initialize_window`.
    pub fn initialize_queue(
        ctx: Context<InitializeQueue>,
        pool_id: u64,
    ) -> Result<()> {
        instructions::initialize::initialize_queue_handler(ctx, pool_id)
    }

    pub fn initialize_user_velocity(
        ctx: Context<InitializeUserVelocity>,
        pool_id: u64,
    ) -> Result<()> {
        instructions::initialize_user_velocity::handler(ctx, pool_id)
    }

    pub fn receive_deposit(
        ctx: Context<ReceiveDeposit>,
        pool_id: u64,
        amount: u64,
    ) -> Result<()> {
        instructions::receive_deposit::handler(ctx, pool_id, amount)
    }

    pub fn approve_manager(
        ctx: Context<ApproveManager>,
        pool_id: u64,
        amount: u64,
    ) -> Result<()> {
        instructions::approve_manager::handler(ctx, pool_id, amount)
    }

    pub fn revoke_approval(ctx: Context<RevokeApproval>, pool_id: u64) -> Result<()> {
        instructions::revoke_approval::handler(ctx, pool_id)
    }

    pub fn withdraw_to(
        ctx: Context<WithdrawTo>,
        pool_id: u64,
        amount: u64,
        tvl: u64,
        user_balance: u64,
        rate_limit_bps: u16,
    ) -> Result<WithdrawDecision> {
        instructions::withdraw_to::handler(
            ctx,
            pool_id,
            amount,
            tvl,
            user_balance,
            rate_limit_bps,
        )
    }

    pub fn process_queue(
        ctx: Context<ProcessQueue>,
        pool_id: u64,
        tvl: u64,
        rate_limit_bps: u16,
    ) -> Result<ProcessDecision> {
        instructions::process_queue::handler(ctx, pool_id, tvl, rate_limit_bps)
    }

    /// Deploy idle Vault balance to a whitelisted adapter. PoC: manager
    /// keypair signs; Mandate `allowed_adapters` is enforced off-chain
    /// pending the Manager program (see
    /// `documents/plans/mock-adapter-and-roles-frontend.md`).
    pub fn deploy_to_adapter(
        ctx: Context<DeployToAdapter>,
        pool_id: u64,
        amount: u64,
    ) -> Result<()> {
        instructions::deploy_to_adapter::handler(ctx, pool_id, amount)
    }
}
