use anchor_lang::prelude::*;

use crate::errors::PositionError;
use crate::position_math::{apply_increment, PositionSnapshot};
use crate::state::{PositionData, POSITION_DATA_SEED};

/// Subsequent deposit on an existing position. Updates shares,
/// principal, and the share-weighted yield entry point. The Metaplex
/// Core Asset is unchanged — only PositionData mutates.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct IncrementPosition<'info> {
    pub vault: Signer<'info>,

    /// CHECK: the investor whose position is being incremented; used
    /// only as a PDA seed. The Vault is the authority — investor
    /// doesn't sign here.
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
    ctx: Context<IncrementPosition>,
    _pool_id: u64,
    new_shares: u64,
    deposit_amount: u64,
    current_share_value: u64,
) -> Result<()> {
    let pd = &mut ctx.accounts.position_data;
    let snapshot = PositionSnapshot {
        shares: pd.shares,
        principal_deposited: pd.principal_deposited,
        yield_entry_point: pd.yield_entry_point,
    };
    let updated = apply_increment(snapshot, new_shares, deposit_amount, current_share_value)?;
    pd.shares = updated.shares;
    pd.principal_deposited = updated.principal_deposited;
    pd.yield_entry_point = updated.yield_entry_point;
    pd.last_interaction = Clock::get()?.unix_timestamp;

    emit!(PositionIncremented {
        pool_id: pd.pool_id,
        investor: pd.investor,
        new_shares,
        deposit_amount,
        new_total_shares: pd.shares,
        new_total_principal: pd.principal_deposited,
        new_yield_entry_point: pd.yield_entry_point,
        timestamp: pd.last_interaction,
    });
    Ok(())
}

#[event]
pub struct PositionIncremented {
    pub pool_id: u64,
    pub investor: Pubkey,
    pub new_shares: u64,
    pub deposit_amount: u64,
    pub new_total_shares: u64,
    pub new_total_principal: u64,
    pub new_yield_entry_point: u64,
    pub timestamp: i64,
}
