use anchor_lang::prelude::*;

use crate::errors::PositionError;
use crate::position_math::{apply_decrement, PositionSnapshot};
use crate::state::{PositionData, POSITION_DATA_SEED};

/// Partial withdraw on an existing position. Yield entry point is
/// **unchanged** — yield is not being collected here; only shares and
/// principal shrink. Caller passes `principal_out` from the
/// shares-manager principal/yield split so the books stay consistent.
///
/// Use `burn_position` when shares hit zero — this instruction does
/// not close the account or burn the Asset.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct DecrementPosition<'info> {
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
    ctx: Context<DecrementPosition>,
    _pool_id: u64,
    shares_burned: u64,
    principal_out: u64,
) -> Result<()> {
    let pd = &mut ctx.accounts.position_data;
    let snapshot = PositionSnapshot {
        shares: pd.shares,
        principal_deposited: pd.principal_deposited,
        yield_entry_point: pd.yield_entry_point,
    };
    let updated = apply_decrement(snapshot, shares_burned, principal_out)?;
    pd.shares = updated.shares;
    pd.principal_deposited = updated.principal_deposited;
    // yield_entry_point intentionally unchanged
    pd.last_interaction = Clock::get()?.unix_timestamp;

    emit!(PositionDecremented {
        pool_id: pd.pool_id,
        investor: pd.investor,
        shares_burned,
        principal_out,
        new_total_shares: pd.shares,
        new_total_principal: pd.principal_deposited,
        timestamp: pd.last_interaction,
    });
    Ok(())
}

#[event]
pub struct PositionDecremented {
    pub pool_id: u64,
    pub investor: Pubkey,
    pub shares_burned: u64,
    pub principal_out: u64,
    pub new_total_shares: u64,
    pub new_total_principal: u64,
    pub timestamp: i64,
}
