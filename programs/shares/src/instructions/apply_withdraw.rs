use anchor_lang::prelude::*;

use crate::errors::SharesError;
use crate::math;
use crate::state::{SharesState, SHARES_SEED};

/// Burn `shares` and return the asset amount the Vault should release. Vault
/// signs as the configured authority. Returns the assets via Anchor return.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct ApplyWithdraw<'info> {
    #[account(
        mut,
        seeds = [SHARES_SEED, &pool_id.to_le_bytes()],
        bump = state.bump,
        has_one = vault @ SharesError::UnauthorizedCaller,
    )]
    pub state: Account<'info, SharesState>,

    pub vault: Signer<'info>,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyWithdrawResult {
    pub assets_out: u64,
    pub principal_out: u64,
    pub yield_out: u64,
}

pub(crate) fn handler(
    ctx: Context<ApplyWithdraw>,
    _pool_id: u64,
    shares: u64,
) -> Result<ApplyWithdrawResult> {
    let state = &mut ctx.accounts.state;

    let assets_out =
        math::compute_assets_for_withdraw(shares, state.total_shares, state.total_assets)?;

    // Split the asset outflow between principal and yield in proportion to
    // the pool composition. Caller can use this to maintain the spec's
    // `principalDeposited` / `yieldEntryPoint` invariants on the Position NFT.
    let total_assets_u = state.total_assets as u128;
    let assets_out_u = assets_out as u128;
    let principal_out = if total_assets_u == 0 {
        0
    } else {
        ((assets_out_u * state.principal_pool as u128) / total_assets_u) as u64
    };
    let yield_out = assets_out
        .checked_sub(principal_out)
        .ok_or(SharesError::MathOverflow)?;

    state.total_shares = state
        .total_shares
        .checked_sub(shares)
        .ok_or(SharesError::MathOverflow)?;
    state.principal_pool = state
        .principal_pool
        .checked_sub(principal_out)
        .ok_or(SharesError::PrincipalUnderflow)?;
    state.yield_pool = state
        .yield_pool
        .checked_sub(yield_out)
        .ok_or(SharesError::YieldUnderflow)?;
    state.total_assets = state
        .total_assets
        .checked_sub(assets_out)
        .ok_or(SharesError::MathOverflow)?;
    state.last_sync_at = Clock::get()?.unix_timestamp;

    emit!(WithdrawApplied {
        pool_id: state.pool_id,
        shares,
        assets_out,
        principal_out,
        yield_out,
        new_total_shares: state.total_shares,
        new_total_assets: state.total_assets,
        timestamp: state.last_sync_at,
    });

    Ok(ApplyWithdrawResult {
        assets_out,
        principal_out,
        yield_out,
    })
}

#[event]
pub struct WithdrawApplied {
    pub pool_id: u64,
    pub shares: u64,
    pub assets_out: u64,
    pub principal_out: u64,
    pub yield_out: u64,
    pub new_total_shares: u64,
    pub new_total_assets: u64,
    pub timestamp: i64,
}
