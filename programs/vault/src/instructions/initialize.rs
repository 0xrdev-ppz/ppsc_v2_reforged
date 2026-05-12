use anchor_lang::prelude::*;
use anchor_spl::token::{Mint, Token, TokenAccount};

use crate::queue::WithdrawalQueue;
use crate::rolling_window::RollingWindow;
use crate::state::{
    PauseLevel, Vault, VaultQueue, VaultWindow, VAULT_QUEUE_SEED, VAULT_SEED, VAULT_USDC_SEED,
    VAULT_WINDOW_SEED,
};

// =============================================================================
// Pool init is split into THREE instructions to fit each handler under the
// SBF VM's 4 KB per-function stack limit:
//
//   1. `initialize_vault`        — Vault + PDA-owned USDC token account
//   2. `initialize_window`       — VaultWindow (rolling 24h rate-limit state)
//   3. `initialize_queue`        — VaultQueue (FIFO withdrawal queue)
//
// Factory script + frontend just call all three in sequence with the same
// pool_id. `init` (not `init_if_needed`) per CLAUDE.md §5.2 #6.
// =============================================================================

#[derive(Accounts)]
#[instruction(pool_id: u64, is_hub: bool)]
pub struct InitializeVault<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    /// USDC mint (or any base-asset mint — pool-specific).
    pub base_asset: Box<Account<'info, Mint>>,

    #[account(
        init,
        payer = payer,
        space = 8 + Vault::INIT_SPACE,
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump,
    )]
    pub vault: Box<Account<'info, Vault>>,

    /// PDA-owned USDC token account. The vault PDA is the SPL owner.
    #[account(
        init,
        payer = payer,
        seeds = [VAULT_USDC_SEED, &pool_id.to_le_bytes()],
        bump,
        token::mint = base_asset,
        token::authority = vault,
    )]
    pub usdc_vault: Box<Account<'info, TokenAccount>>,

    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub(crate) fn handler(
    ctx: Context<InitializeVault>,
    pool_id: u64,
    is_hub: bool,
    manager: Pubkey,
    mandate: Pubkey,
    shares_state: Pubkey,
) -> Result<()> {
    let vault = &mut ctx.accounts.vault;
    vault.bump = ctx.bumps.vault;
    vault.pool_id = pool_id;
    vault.manager = manager;
    vault.base_asset = ctx.accounts.base_asset.key();
    vault.usdc_vault = ctx.accounts.usdc_vault.key();
    vault.mandate = mandate;
    vault.shares_state = shares_state;
    vault.is_hub = is_hub;
    vault.total_deposited_cumulative = 0;
    vault.total_withdrawn_cumulative = 0;
    vault.current_approval = 0;
    vault.emergency_initiated_at = 0;
    vault.pause_level = PauseLevel::None;
    vault._reserved = [0u8; 256];

    emit!(VaultInitialized {
        pool_id,
        vault: vault.key(),
        manager: vault.manager,
        usdc_vault: vault.usdc_vault,
        is_hub,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct VaultInitialized {
    pub pool_id: u64,
    pub vault: Pubkey,
    pub manager: Pubkey,
    pub usdc_vault: Pubkey,
    pub is_hub: bool,
    pub timestamp: i64,
}

// =============================================================================
// initialize_window — creates the VaultWindow PDA (24h rolling state).
// =============================================================================

#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct InitializeWindow<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    #[account(
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Box<Account<'info, Vault>>,

    #[account(
        init,
        payer = payer,
        space = 8 + VaultWindow::INIT_SPACE,
        seeds = [VAULT_WINDOW_SEED, &pool_id.to_le_bytes()],
        bump,
    )]
    pub window: Box<Account<'info, VaultWindow>>,

    pub system_program: Program<'info, System>,
}

pub(crate) fn initialize_window_handler(
    ctx: Context<InitializeWindow>,
    _pool_id: u64,
) -> Result<()> {
    let window = &mut ctx.accounts.window;
    window.bump = ctx.bumps.window;
    window.vault = ctx.accounts.vault.key();
    window.window = RollingWindow::new();

    emit!(WindowInitialized {
        pool_id: ctx.accounts.vault.pool_id,
        vault: ctx.accounts.vault.key(),
        capacity: crate::rolling_window::WINDOW_CAPACITY as u16,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct WindowInitialized {
    pub pool_id: u64,
    pub vault: Pubkey,
    pub capacity: u16,
    pub timestamp: i64,
}

// =============================================================================
// initialize_queue — creates the VaultQueue PDA (FIFO withdrawal queue).
// =============================================================================

#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct InitializeQueue<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    #[account(
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Box<Account<'info, Vault>>,

    #[account(
        init,
        payer = payer,
        space = 8 + VaultQueue::INIT_SPACE,
        seeds = [VAULT_QUEUE_SEED, &pool_id.to_le_bytes()],
        bump,
    )]
    pub queue: Box<Account<'info, VaultQueue>>,

    pub system_program: Program<'info, System>,
}

pub(crate) fn initialize_queue_handler(
    ctx: Context<InitializeQueue>,
    _pool_id: u64,
) -> Result<()> {
    let queue = &mut ctx.accounts.queue;
    queue.bump = ctx.bumps.queue;
    queue.vault = ctx.accounts.vault.key();
    queue.queue = WithdrawalQueue::new();

    emit!(QueueInitialized {
        pool_id: ctx.accounts.vault.pool_id,
        vault: ctx.accounts.vault.key(),
        capacity: crate::queue::QUEUE_CAPACITY as u16,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct QueueInitialized {
    pub pool_id: u64,
    pub vault: Pubkey,
    pub capacity: u16,
    pub timestamp: i64,
}
