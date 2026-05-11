use anchor_lang::prelude::*;

use crate::errors::SharesError;
use crate::math;
use crate::state::{SharesState, SHARES_SEED};

/// Update the pool's `total_assets` to reflect a new measured TVL — typically
/// after the Manager harvests yield from a strategy or after the Oracle
/// re-prices held positions.
///
/// `new_total_assets` must equal `principal_pool` plus the new yield_pool.
/// We accept the new value, recompute `yield_pool` as the delta, and refuse
/// any sync that would make principal_pool > new_total_assets (which would
/// imply principal loss without an explicit `apply_loss` path).
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct SyncYield<'info> {
    #[account(
        mut,
        seeds = [SHARES_SEED, &pool_id.to_le_bytes()],
        bump = state.bump,
        has_one = vault @ SharesError::UnauthorizedCaller,
    )]
    pub state: Account<'info, SharesState>,

    pub vault: Signer<'info>,
}

pub(crate) fn handler(
    ctx: Context<SyncYield>,
    _pool_id: u64,
    new_total_assets: u64,
) -> Result<()> {
    let state = &mut ctx.accounts.state;
    require!(
        new_total_assets >= state.principal_pool,
        SharesError::PrincipalUnderflow
    );

    state.yield_pool = new_total_assets - state.principal_pool;
    state.total_assets = new_total_assets;
    state.last_sync_at = Clock::get()?.unix_timestamp;

    let v = math::share_value_scaled(state.total_shares, state.total_assets)?;
    if v > state.high_water_mark_scaled {
        state.high_water_mark_scaled = v;
    }

    emit!(YieldSynced {
        pool_id: state.pool_id,
        new_total_assets,
        new_yield_pool: state.yield_pool,
        share_value_scaled: v,
        high_water_mark_scaled: state.high_water_mark_scaled,
        timestamp: state.last_sync_at,
    });

    Ok(())
}

#[event]
pub struct YieldSynced {
    pub pool_id: u64,
    pub new_total_assets: u64,
    pub new_yield_pool: u64,
    pub share_value_scaled: u64,
    pub high_water_mark_scaled: u64,
    pub timestamp: i64,
}
