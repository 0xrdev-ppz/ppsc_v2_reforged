use anchor_lang::prelude::*;
use anchor_spl::token::{Mint, Token, TokenAccount};

use crate::state::*;

/// Creates the adapter's state PDA and a PDA-owned SPL token vault.
///
/// Boxed accounts to stay within the SBF 4 KB per-function stack budget
/// (see `documents/known-issues.md` §3).
#[derive(Accounts)]
#[instruction(adapter_id: u64)]
pub struct InitializeAdapter<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    /// CHECK: pubkey recorded in adapter_state.manager. Not validated here;
    /// downstream instructions enforce `adapter_state.manager == signer`.
    pub manager: UncheckedAccount<'info>,

    /// CHECK: Vault PDA permitted to deposit into this adapter. Recorded
    /// in adapter_state.authorized_vault; downstream off-chain tooling
    /// derives the same value from `[VAULT_SEED, pool_id]` under the vault
    /// program ID.
    pub authorized_vault: UncheckedAccount<'info>,

    pub token_mint: Box<Account<'info, Mint>>,

    #[account(
        init,
        payer = payer,
        space = 8 + AdapterState::INIT_SPACE,
        seeds = [ADAPTER_SEED, &adapter_id.to_le_bytes()],
        bump,
    )]
    pub adapter_state: Box<Account<'info, AdapterState>>,

    #[account(
        init,
        payer = payer,
        token::mint = token_mint,
        token::authority = adapter_state,
        seeds = [ADAPTER_TOKEN_VAULT_SEED, &adapter_id.to_le_bytes()],
        bump,
    )]
    pub adapter_token_vault: Box<Account<'info, TokenAccount>>,

    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
    pub rent: Sysvar<'info, Rent>,
}

pub fn handler(ctx: Context<InitializeAdapter>, adapter_id: u64) -> Result<()> {
    let state = &mut ctx.accounts.adapter_state;
    state.bump = ctx.bumps.adapter_state;
    state.adapter_id = adapter_id;
    state.manager = ctx.accounts.manager.key();
    state.authorized_vault = ctx.accounts.authorized_vault.key();
    state.token_mint = ctx.accounts.token_mint.key();
    state._reserved = [0u8; 128];

    emit!(AdapterInitialized {
        adapter_id,
        manager: state.manager,
        authorized_vault: state.authorized_vault,
        token_mint: state.token_mint,
    });
    Ok(())
}

#[event]
pub struct AdapterInitialized {
    pub adapter_id: u64,
    pub manager: Pubkey,
    pub authorized_vault: Pubkey,
    pub token_mint: Pubkey,
}
