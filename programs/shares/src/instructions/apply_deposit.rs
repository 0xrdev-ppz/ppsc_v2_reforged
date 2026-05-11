use anchor_lang::prelude::*;

use crate::errors::SharesError;
use crate::math;
use crate::state::{SharesState, SHARES_SEED};

/// CPI'd by the Vault program after a USDC deposit lands. Computes shares
/// to mint, updates pool state, and returns the share count via Anchor's
/// return-value mechanism (caller reads via `get_return_data`).
///
/// The `vault_authority` signer must match `state.vault` — this is the only
/// entity allowed to mutate share state.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct ApplyDeposit<'info> {
    #[account(
        mut,
        seeds = [SHARES_SEED, &pool_id.to_le_bytes()],
        bump = state.bump,
        has_one = vault @ SharesError::UnauthorizedCaller,
    )]
    pub state: Account<'info, SharesState>,

    /// Vault PDA (signer; signs via `invoke_signed` with the Vault's seeds).
    pub vault: Signer<'info>,
}

/// Result returned to the caller. Encoded via Anchor's automatic
/// return-value serialization.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyDepositResult {
    pub user_shares: u64,
    pub dead_shares_minted: u64,
}

pub(crate) fn handler(
    ctx: Context<ApplyDeposit>,
    _pool_id: u64,
    amount: u64,
) -> Result<ApplyDepositResult> {
    let state = &mut ctx.accounts.state;
    let result = if state.is_first_deposit() {
        let split = math::compute_first_deposit_split(amount)?;
        let total = split
            .user_shares
            .checked_add(split.dead_shares)
            .ok_or(SharesError::MathOverflow)?;
        state.total_shares = state
            .total_shares
            .checked_add(total)
            .ok_or(SharesError::MathOverflow)?;
        state.dead_shares = state
            .dead_shares
            .checked_add(split.dead_shares)
            .ok_or(SharesError::MathOverflow)?;
        ApplyDepositResult {
            user_shares: split.user_shares,
            dead_shares_minted: split.dead_shares,
        }
    } else {
        let user_shares =
            math::compute_shares_for_deposit(amount, state.total_shares, state.total_assets)?;
        state.total_shares = state
            .total_shares
            .checked_add(user_shares)
            .ok_or(SharesError::MathOverflow)?;
        ApplyDepositResult {
            user_shares,
            dead_shares_minted: 0,
        }
    };

    state.principal_pool = state
        .principal_pool
        .checked_add(amount)
        .ok_or(SharesError::MathOverflow)?;
    state.total_assets = state
        .total_assets
        .checked_add(amount)
        .ok_or(SharesError::MathOverflow)?;
    state.last_sync_at = Clock::get()?.unix_timestamp;

    update_hwm_if_needed(state)?;

    emit!(DepositApplied {
        pool_id: state.pool_id,
        amount,
        user_shares: result.user_shares,
        dead_shares: result.dead_shares_minted,
        new_total_shares: state.total_shares,
        new_total_assets: state.total_assets,
        timestamp: state.last_sync_at,
    });

    Ok(result)
}

fn update_hwm_if_needed(state: &mut SharesState) -> Result<()> {
    let v = math::share_value_scaled(state.total_shares, state.total_assets)?;
    if v > state.high_water_mark_scaled {
        state.high_water_mark_scaled = v;
    }
    Ok(())
}

#[event]
pub struct DepositApplied {
    pub pool_id: u64,
    pub amount: u64,
    pub user_shares: u64,
    pub dead_shares: u64,
    pub new_total_shares: u64,
    pub new_total_assets: u64,
    pub timestamp: i64,
}
