use anchor_lang::prelude::*;

use crate::state::{SharesState, SHARES_SEED};

/// One-shot initialization of the per-pool [`SharesState`]. Called by the
/// Factory at pool creation. No re-init path — `init` (not `init_if_needed`)
/// per `../../CLAUDE.md` §5.2 #6.
#[derive(Accounts)]
#[instruction(pool_id: u64, vault: Pubkey)]
pub struct InitializeShares<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    #[account(
        init,
        payer = payer,
        space = 8 + SharesState::INIT_SPACE,
        seeds = [SHARES_SEED, &pool_id.to_le_bytes()],
        bump,
    )]
    pub state: Account<'info, SharesState>,

    pub system_program: Program<'info, System>,
}

pub(crate) fn handler(ctx: Context<InitializeShares>, pool_id: u64, vault: Pubkey) -> Result<()> {
    let state = &mut ctx.accounts.state;
    state.bump = ctx.bumps.state;
    state.pool_id = pool_id;
    state.vault = vault;
    state.total_shares = 0;
    state.total_assets = 0;
    state.principal_pool = 0;
    state.yield_pool = 0;
    state.dead_shares = 0;
    state.high_water_mark_scaled = 0;
    state.last_sync_at = Clock::get()?.unix_timestamp;
    state._reserved = [0u8; 256];

    emit!(SharesInitialized {
        pool_id,
        vault,
        timestamp: state.last_sync_at,
    });
    Ok(())
}

#[event]
pub struct SharesInitialized {
    pub pool_id: u64,
    pub vault: Pubkey,
    pub timestamp: i64,
}
