use anchor_lang::prelude::*;
use anchor_spl::token::{self, Revoke, Token, TokenAccount};

use crate::errors::VaultError;
use crate::state::{Vault, VAULT_SEED, VAULT_USDC_SEED};

/// Revoke any outstanding SPL delegate approval to the Manager. Resets
/// `current_approval` to zero — even if the SPL on-chain delegate state
/// was already partially consumed, the on-chain authority is now revoked
/// and our bookkeeping reflects that.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct RevokeApproval<'info> {
    /// Manager signer (the only entity allowed to revoke their own
    /// delegation).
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

pub(crate) fn handler(ctx: Context<RevokeApproval>, pool_id: u64) -> Result<()> {
    let vault_bump = ctx.accounts.vault.bump;
    let pool_id_le = pool_id.to_le_bytes();
    let signer_seeds: &[&[&[u8]]] = &[&[VAULT_SEED, pool_id_le.as_ref(), &[vault_bump]]];

    let cpi_accounts = Revoke {
        source: ctx.accounts.usdc_vault.to_account_info(),
        authority: ctx.accounts.vault.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(
        ctx.accounts.token_program.to_account_info(),
        cpi_accounts,
        signer_seeds,
    );
    token::revoke(cpi_ctx)?;

    let vault = &mut ctx.accounts.vault;
    let prior = vault.current_approval;
    vault.current_approval = 0;

    emit!(ApprovalRevoked {
        pool_id: vault.pool_id,
        manager: ctx.accounts.manager.key(),
        prior_approval: prior,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct ApprovalRevoked {
    pub pool_id: u64,
    pub manager: Pubkey,
    pub prior_approval: u64,
    pub timestamp: i64,
}
