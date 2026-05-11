use anchor_lang::prelude::*;

use crate::errors::PositionError;
use crate::state::{PositionData, POSITION_DATA_SEED};

/// Close a fully-emptied position. Closes the PositionData PDA, returning
/// rent to `payer`. The corresponding Metaplex Core Asset burn is deferred
/// to Phase 1.5 — see `crate::core_asset`.
///
/// **Asserts shares == 0.** Caller must have already called
/// `decrement_position` to drain the position. This is intentional —
/// it forces an explicit "I've collected all my assets" step before
/// proof-of-balance disappears.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct BurnPosition<'info> {
    /// Receives the rent from the closed PositionData account.
    #[account(mut)]
    pub payer: Signer<'info>,

    pub vault: Signer<'info>,

    /// CHECK: PDA seed only.
    pub investor: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [POSITION_DATA_SEED, &pool_id.to_le_bytes(), investor.key().as_ref()],
        bump = position_data.bump,
        has_one = vault @ PositionError::UnauthorizedCaller,
        has_one = investor @ PositionError::PositionNotFound,
        close = payer,
    )]
    pub position_data: Account<'info, PositionData>,
}

pub(crate) fn handler(ctx: Context<BurnPosition>, _pool_id: u64) -> Result<()> {
    let pd = &ctx.accounts.position_data;
    require!(pd.shares == 0, PositionError::PositionNotEmpty);

    emit!(PositionBurned {
        pool_id: pd.pool_id,
        investor: pd.investor,
        asset: pd.asset,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct PositionBurned {
    pub pool_id: u64,
    pub investor: Pubkey,
    pub asset: Pubkey,
    pub timestamp: i64,
}
