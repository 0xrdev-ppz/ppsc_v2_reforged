use anchor_lang::prelude::*;

use crate::state::{UserVelocity, Vault, USER_VELOCITY_SEED, VAULT_SEED};
use crate::velocity::VelocityState;

/// Create a fresh per-user velocity-tracking PDA for `(pool_id, user)`.
///
/// Permissionless — anyone can pay the rent for any user. The instruction
/// is `init` (not `init_if_needed`), so a per-user PDA exists at most once.
/// Subsequent withdrawals by the user reuse this account.
///
/// CLAUDE.md §5.2 #6 forbids `init_if_needed`; we sidestep with an explicit
/// one-shot setup step instead. The setup is cheap (rent for ~150 bytes)
/// and decoupled from the first withdraw, so callers can batch it whenever
/// convenient.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct InitializeUserVelocity<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    /// CHECK: the user the velocity state tracks; used only as a PDA seed.
    pub user: UncheckedAccount<'info>,

    #[account(
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        init,
        payer = payer,
        space = 8 + UserVelocity::INIT_SPACE,
        seeds = [USER_VELOCITY_SEED, &pool_id.to_le_bytes(), user.key().as_ref()],
        bump,
    )]
    pub user_velocity: Account<'info, UserVelocity>,

    pub system_program: Program<'info, System>,
}

pub(crate) fn handler(ctx: Context<InitializeUserVelocity>, _pool_id: u64) -> Result<()> {
    let uv = &mut ctx.accounts.user_velocity;
    uv.bump = ctx.bumps.user_velocity;
    uv.vault = ctx.accounts.vault.key();
    uv.user = ctx.accounts.user.key();
    uv.state = VelocityState::new();
    uv._reserved = [0u8; 64];

    emit!(UserVelocityInitialized {
        vault: uv.vault,
        user: uv.user,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct UserVelocityInitialized {
    pub vault: Pubkey,
    pub user: Pubkey,
    pub timestamp: i64,
}
