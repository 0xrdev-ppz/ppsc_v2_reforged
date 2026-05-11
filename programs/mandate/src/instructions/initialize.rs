use anchor_lang::prelude::*;

use crate::state::{Mandate, MandateInitArgs, MANDATE_SEED};

/// One-shot initialization of a Mandate. Cannot be re-run for the same
/// `pool_id` (PDA already exists). No update path exists by design — the
/// Mandate is immutable for the lifetime of the pool (CLAUDE.md §3 #1).
///
/// `init` (not `init_if_needed`) is intentional. Re-initialization is a
/// known Solana pitfall and is forbidden here per CLAUDE.md §5.2 #6.
#[derive(Accounts)]
#[instruction(pool_id: u64, _args: MandateInitArgs)]
pub struct InitializeMandate<'info> {
    /// Account that pays rent for the Mandate PDA. Typically the Factory
    /// program (CPI) or a privileged init authority.
    #[account(mut)]
    pub payer: Signer<'info>,

    /// Authority recorded for accountability. Has no post-init powers.
    /// CHECK: Recorded only; Mandate has no functions that consult it.
    pub authority: UncheckedAccount<'info>,

    #[account(
        init,
        payer = payer,
        space = 8 + Mandate::INIT_SPACE,
        seeds = [MANDATE_SEED, &pool_id.to_le_bytes()],
        bump,
    )]
    pub mandate: Account<'info, Mandate>,

    pub system_program: Program<'info, System>,
}

pub(crate) fn handler(
    ctx: Context<InitializeMandate>,
    pool_id: u64,
    args: MandateInitArgs,
) -> Result<()> {
    args.validate()?;

    let mandate = &mut ctx.accounts.mandate;
    mandate.bump = ctx.bumps.mandate;
    mandate.pool_id = pool_id;
    mandate.authority = ctx.accounts.authority.key();
    mandate.initialized_at = Clock::get()?.unix_timestamp;

    mandate.allowed_adapters = args.allowed_adapters;
    mandate.allowed_tokens = args.allowed_tokens;
    mandate.max_single_exposure_bps = args.max_single_exposure_bps;
    mandate.max_allocation_per_token_bps = args.max_allocation_per_token_bps;
    mandate.max_drawdown_bps = args.max_drawdown_bps;
    mandate.min_idle_ratio_bps = args.min_idle_ratio_bps;
    mandate.allow_leverage = args.allow_leverage;
    mandate.max_leverage_ratio_bps = args.max_leverage_ratio_bps;
    mandate.manager_min_stake_bps = args.manager_min_stake_bps;
    mandate.massive_withdraw_threshold_bps = args.massive_withdraw_threshold_bps;
    mandate.grace_period_seconds = args.grace_period_seconds;
    mandate.max_concurrent_positions = args.max_concurrent_positions;
    mandate.cross_chain_allocation_bps = args.cross_chain_allocation_bps;
    mandate.allowed_satellite_chains = args.allowed_satellite_chains;
    mandate.allowed_bridges = args.allowed_bridges;
    mandate.execution_levels = args.execution_levels;
    mandate.withdrawal_rate_limit_bps = args.withdrawal_rate_limit_bps;
    mandate.oracle_config = args.oracle_config;
    mandate._reserved = [0u8; 256];

    emit!(MandateInitialized {
        pool_id,
        authority: mandate.authority,
        timestamp: mandate.initialized_at,
    });

    Ok(())
}

/// Emitted once per pool, on Mandate creation. Same logical name as the
/// EVM event for cross-runtime consistency (CLAUDE.md §6).
#[event]
pub struct MandateInitialized {
    pub pool_id: u64,
    pub authority: Pubkey,
    pub timestamp: i64,
}
