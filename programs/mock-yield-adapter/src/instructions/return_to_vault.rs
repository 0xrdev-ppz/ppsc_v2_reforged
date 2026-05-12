use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::errors::AdapterError;
use crate::state::*;

/// Returns `amount` tokens from the adapter's PDA-owned vault back to the
/// Vault's token ATA. Signed by the adapter PDA (the SPL token authority of
/// `adapter_token_vault`). Only the configured `manager` may invoke.
#[derive(Accounts)]
#[instruction(adapter_id: u64)]
pub struct ReturnToVault<'info> {
    pub manager: Signer<'info>,

    #[account(
        seeds = [ADAPTER_SEED, &adapter_id.to_le_bytes()],
        bump = adapter_state.bump,
        constraint = adapter_state.manager == manager.key() @ AdapterError::UnauthorizedManager,
    )]
    pub adapter_state: Box<Account<'info, AdapterState>>,

    #[account(
        mut,
        seeds = [ADAPTER_TOKEN_VAULT_SEED, &adapter_id.to_le_bytes()],
        bump,
        constraint = adapter_token_vault.mint == adapter_state.token_mint @ AdapterError::MintMismatch,
    )]
    pub adapter_token_vault: Box<Account<'info, TokenAccount>>,

    /// CHECK: destination — the Vault's token ATA. Mint + ownership are
    /// validated by the SPL token program during transfer.
    #[account(mut)]
    pub vault_token_ata: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
}

pub fn handler(ctx: Context<ReturnToVault>, adapter_id: u64, amount: u64) -> Result<()> {
    require!(amount > 0, AdapterError::ZeroAmount);

    let adapter_id_le = adapter_id.to_le_bytes();
    let bump = ctx.accounts.adapter_state.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[ADAPTER_SEED, adapter_id_le.as_ref(), &[bump]]];

    let cpi_accounts = Transfer {
        from: ctx.accounts.adapter_token_vault.to_account_info(),
        to: ctx.accounts.vault_token_ata.to_account_info(),
        authority: ctx.accounts.adapter_state.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(
        ctx.accounts.token_program.to_account_info(),
        cpi_accounts,
        signer_seeds,
    );
    token::transfer(cpi_ctx, amount)?;

    emit!(ReturnedToVault { adapter_id, amount });
    Ok(())
}

#[event]
pub struct ReturnedToVault {
    pub adapter_id: u64,
    pub amount: u64,
}
