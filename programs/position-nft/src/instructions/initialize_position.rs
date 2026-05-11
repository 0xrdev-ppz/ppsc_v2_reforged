use anchor_lang::prelude::*;

use crate::position_math::{apply_increment, PositionSnapshot};
use crate::state::{PositionData, POSITION_DATA_SEED};

/// Open a new position for `investor` in `pool_id`. Initializes the
/// PositionData PDA. The corresponding Metaplex Core Asset minting is
/// deferred to Phase 1.5 — see `crate::core_asset` for context.
///
/// Caller is the Vault, signing as the configured `vault` authority.
/// One-shot — re-init at the same `(pool_id, investor)` is impossible
/// because the PositionData PDA already exists.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct InitializePosition<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    /// Vault PDA (signer). Recorded on the position; matched by every
    /// future mutation via `has_one = vault`.
    pub vault: Signer<'info>,

    /// CHECK: the wallet that will own the Position. Stored on
    /// PositionData; not deserialized here.
    pub investor: UncheckedAccount<'info>,

    #[account(
        init,
        payer = payer,
        space = 8 + PositionData::INIT_SPACE,
        seeds = [POSITION_DATA_SEED, &pool_id.to_le_bytes(), investor.key().as_ref()],
        bump,
    )]
    pub position_data: Account<'info, PositionData>,

    pub system_program: Program<'info, System>,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug)]
pub struct InitializePositionArgs {
    pub new_shares: u64,
    pub deposit_amount: u64,
    pub current_share_value: u64,
    pub referrer: Pubkey,
    pub is_manager: bool,
    pub manager_freeze_until: i64,
}

pub(crate) fn handler(
    ctx: Context<InitializePosition>,
    pool_id: u64,
    args: InitializePositionArgs,
) -> Result<()> {
    let now = Clock::get()?.unix_timestamp;
    let investor_key = ctx.accounts.investor.key();
    let vault_key = ctx.accounts.vault.key();

    // Position math (validated by the TDD-tested module).
    let updated = apply_increment(
        PositionSnapshot {
            shares: 0,
            principal_deposited: 0,
            yield_entry_point: 0,
        },
        args.new_shares,
        args.deposit_amount,
        args.current_share_value,
    )?;

    // Persist PositionData. `asset` is a placeholder until Phase 1.5
    // wires up the Metaplex Core Asset mint.
    let pd = &mut ctx.accounts.position_data;
    pd.bump = ctx.bumps.position_data;
    pd.pool_id = pool_id;
    pd.vault = vault_key;
    pd.investor = investor_key;
    pd.asset = Pubkey::default();
    pd.shares = updated.shares;
    pd.principal_deposited = updated.principal_deposited;
    pd.yield_entry_point = updated.yield_entry_point;
    pd.referrer = args.referrer;
    pd.is_manager = args.is_manager;
    pd.manager_freeze_until = if args.is_manager {
        args.manager_freeze_until
    } else {
        0
    };
    pd.last_interaction = now;
    pd.created_at = now;
    pd._reserved = [0u8; 256];

    emit!(PositionInitialized {
        pool_id,
        investor: investor_key,
        asset: pd.asset,
        shares: pd.shares,
        principal_deposited: pd.principal_deposited,
        yield_entry_point: pd.yield_entry_point,
        is_manager: pd.is_manager,
        timestamp: now,
    });
    Ok(())
}

#[event]
pub struct PositionInitialized {
    pub pool_id: u64,
    pub investor: Pubkey,
    pub asset: Pubkey,
    pub shares: u64,
    pub principal_deposited: u64,
    pub yield_entry_point: u64,
    pub is_manager: bool,
    pub timestamp: i64,
}
