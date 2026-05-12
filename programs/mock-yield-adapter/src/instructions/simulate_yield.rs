use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::errors::AdapterError;
use crate::state::*;

/// Simulates yield by accepting `amount` tokens from the manager's own
/// token ATA into the adapter's vault. The adapter balance increases as if
/// the strategy earned that amount; subsequent `return_to_vault` calls
/// move the simulated gains back to the Vault.
///
/// Devnet-only sugar: real adapters earn yield by CPI'ing into an
/// underlying strategy/DEX.
#[derive(Accounts)]
#[instruction(adapter_id: u64)]
pub struct SimulateYield<'info> {
    pub manager: Signer<'info>,

    #[account(
        seeds = [ADAPTER_SEED, &adapter_id.to_le_bytes()],
        bump = adapter_state.bump,
        constraint = adapter_state.manager == manager.key() @ AdapterError::UnauthorizedManager,
    )]
    pub adapter_state: Box<Account<'info, AdapterState>>,

    /// CHECK: manager-owned token ATA (source). Ownership + mint validated
    /// by the SPL token program at transfer time.
    #[account(mut)]
    pub manager_token_ata: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [ADAPTER_TOKEN_VAULT_SEED, &adapter_id.to_le_bytes()],
        bump,
        constraint = adapter_token_vault.mint == adapter_state.token_mint @ AdapterError::MintMismatch,
    )]
    pub adapter_token_vault: Box<Account<'info, TokenAccount>>,

    pub token_program: Program<'info, Token>,
}

pub fn handler(ctx: Context<SimulateYield>, adapter_id: u64, amount: u64) -> Result<()> {
    require!(amount > 0, AdapterError::ZeroAmount);

    let cpi_accounts = Transfer {
        from: ctx.accounts.manager_token_ata.to_account_info(),
        to: ctx.accounts.adapter_token_vault.to_account_info(),
        authority: ctx.accounts.manager.to_account_info(),
    };
    let cpi_ctx = CpiContext::new(
        ctx.accounts.token_program.to_account_info(),
        cpi_accounts,
    );
    token::transfer(cpi_ctx, amount)?;

    emit!(YieldSimulated { adapter_id, amount });
    Ok(())
}

#[event]
pub struct YieldSimulated {
    pub adapter_id: u64,
    pub amount: u64,
}
