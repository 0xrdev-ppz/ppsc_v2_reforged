use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::errors::VaultError;
use crate::state::{Vault, VAULT_SEED, VAULT_USDC_SEED};

/// Deploys `amount` of the Vault's idle base-asset balance to an adapter's
/// PDA-owned token account. Signed by the Vault's configured manager.
///
/// PoC scope (CLAUDE.md §3 #7 says adapters must be stateless wrappers and
/// adapter selection must be Mandate-whitelisted via the Manager program):
///
/// - **Mandate allowed_adapters check** is enforced off-chain by tooling;
///   the on-chain check belongs in a future Manager program and is tracked
///   in `documents/plans/mock-adapter-and-roles-frontend.md` Phase C.
/// - **Bounded approvals** (CLAUDE.md §3 #6) are bypassed for the PoC —
///   the Vault PDA directly signs the transfer rather than approving the
///   Manager as delegate. This is acceptable because the PoC has no
///   Manager program: the manager keypair signs the Vault instruction
///   directly.
///
/// These shortcuts are explicitly PoC-only and must not ship to mainnet.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct DeployToAdapter<'info> {
    pub manager: Signer<'info>,

    #[account(
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
        constraint = vault.manager == manager.key() @ VaultError::UnauthorizedManager,
    )]
    pub vault: Box<Account<'info, Vault>>,

    #[account(
        mut,
        seeds = [VAULT_USDC_SEED, &pool_id.to_le_bytes()],
        bump,
        constraint = usdc_vault.key() == vault.usdc_vault @ VaultError::UnauthorizedAuthority,
    )]
    pub usdc_vault: Box<Account<'info, TokenAccount>>,

    /// CHECK: destination — the adapter's PDA-owned token ATA. Mint +
    /// ownership are validated by the SPL token program during transfer.
    #[account(mut)]
    pub adapter_token_vault: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
}

pub(crate) fn handler(ctx: Context<DeployToAdapter>, pool_id: u64, amount: u64) -> Result<()> {
    require!(amount > 0, VaultError::ZeroWithdraw);
    require!(
        ctx.accounts.usdc_vault.amount >= amount,
        VaultError::InsufficientIdleBalance
    );

    let pool_id_le = pool_id.to_le_bytes();
    let bump = ctx.accounts.vault.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[VAULT_SEED, pool_id_le.as_ref(), &[bump]]];

    let cpi_accounts = Transfer {
        from: ctx.accounts.usdc_vault.to_account_info(),
        to: ctx.accounts.adapter_token_vault.to_account_info(),
        authority: ctx.accounts.vault.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(
        ctx.accounts.token_program.to_account_info(),
        cpi_accounts,
        signer_seeds,
    );
    token::transfer(cpi_ctx, amount)?;

    emit!(DeployedToAdapter {
        pool_id,
        amount,
        adapter_token_vault: ctx.accounts.adapter_token_vault.key(),
    });
    Ok(())
}

#[event]
pub struct DeployedToAdapter {
    pub pool_id: u64,
    pub amount: u64,
    pub adapter_token_vault: Pubkey,
}
