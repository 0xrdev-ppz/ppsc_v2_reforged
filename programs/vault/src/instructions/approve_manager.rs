use anchor_lang::prelude::*;
use anchor_spl::token::{self, Approve, Token, TokenAccount};

use crate::errors::VaultError;
use crate::state::{Vault, VAULT_SEED, VAULT_USDC_SEED};

/// Grant the Manager a **bounded** SPL delegate approval over the vault's
/// USDC. Per CLAUDE.md §3 #6 — never `u64::MAX`; always per-operation.
///
/// The Manager is expected to call `revoke_approval` (or fully consume the
/// approval and the SPL runtime decrements it to zero) after the operation
/// completes. The `current_approval` counter on the vault tracks the
/// outstanding amount so we can detect drift.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct ApproveManager<'info> {
    /// Manager signer. Must match `vault.manager`.
    pub manager: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
        has_one = manager @ VaultError::UnauthorizedManager,
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        mut,
        seeds = [VAULT_USDC_SEED, &pool_id.to_le_bytes()],
        bump,
        constraint = usdc_vault.key() == vault.usdc_vault @ VaultError::UnauthorizedAuthority,
    )]
    pub usdc_vault: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

pub(crate) fn handler(ctx: Context<ApproveManager>, pool_id: u64, amount: u64) -> Result<()> {
    require!(amount > 0, VaultError::ZeroDeposit);

    let vault_key = ctx.accounts.vault.key();
    let vault_bump = ctx.accounts.vault.bump;
    let pool_id_le = pool_id.to_le_bytes();
    let signer_seeds: &[&[&[u8]]] = &[&[VAULT_SEED, pool_id_le.as_ref(), &[vault_bump]]];

    let cpi_accounts = Approve {
        to: ctx.accounts.usdc_vault.to_account_info(),
        delegate: ctx.accounts.manager.to_account_info(),
        authority: ctx.accounts.vault.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(
        ctx.accounts.token_program.to_account_info(),
        cpi_accounts,
        signer_seeds,
    );
    token::approve(cpi_ctx, amount)?;

    let vault = &mut ctx.accounts.vault;
    vault.current_approval = vault
        .current_approval
        .checked_add(amount)
        .ok_or(VaultError::MathOverflow)?;

    emit!(ManagerApproved {
        pool_id: vault.pool_id,
        manager: ctx.accounts.manager.key(),
        amount,
        new_total_approval: vault.current_approval,
        timestamp: Clock::get()?.unix_timestamp,
    });
    let _ = vault_key;
    Ok(())
}

#[event]
pub struct ManagerApproved {
    pub pool_id: u64,
    pub manager: Pubkey,
    pub amount: u64,
    pub new_total_approval: u64,
    pub timestamp: i64,
}
