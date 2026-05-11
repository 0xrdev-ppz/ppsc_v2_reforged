use anchor_lang::prelude::*;

use crate::errors::PositionError;
use crate::position_math::compute_pending_yield;
use crate::state::{PositionData, POSITION_DATA_SEED};

/// Compute the position's pending yield, reset its yield entry point
/// to `current_share_value`, and return the pending amount via Anchor's
/// return-value mechanism so the Vault can transfer USDC accordingly.
///
/// This handler does not move USDC. It updates the bookkeeping; the
/// Vault is responsible for the actual transfer.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct CollectYield<'info> {
    pub vault: Signer<'info>,

    /// CHECK: PDA seed only.
    pub investor: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [POSITION_DATA_SEED, &pool_id.to_le_bytes(), investor.key().as_ref()],
        bump = position_data.bump,
        has_one = vault @ PositionError::UnauthorizedCaller,
        has_one = investor @ PositionError::PositionNotFound,
    )]
    pub position_data: Account<'info, PositionData>,
}

pub(crate) fn handler(
    ctx: Context<CollectYield>,
    _pool_id: u64,
    current_share_value: u64,
) -> Result<u64> {
    let pd = &mut ctx.accounts.position_data;
    let pending = compute_pending_yield(pd.shares, current_share_value, pd.yield_entry_point)?;
    pd.yield_entry_point = current_share_value;
    pd.last_interaction = Clock::get()?.unix_timestamp;

    emit!(YieldCollected {
        pool_id: pd.pool_id,
        investor: pd.investor,
        pending_yield: pending,
        new_yield_entry_point: pd.yield_entry_point,
        timestamp: pd.last_interaction,
    });
    Ok(pending)
}

#[event]
pub struct YieldCollected {
    pub pool_id: u64,
    pub investor: Pubkey,
    pub pending_yield: u64,
    pub new_yield_entry_point: u64,
    pub timestamp: i64,
}
