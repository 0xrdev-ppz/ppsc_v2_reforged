use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::errors::VaultError;
use crate::state::{PauseLevel, Vault, VAULT_SEED, VAULT_USDC_SEED};

/// Receive a deposit of `amount` USDC from `depositor_usdc` into the
/// vault's PDA-owned USDC account. Caller (`authority`) is the Router PDA
/// — it has authority to move funds out of `depositor_usdc` (the user
/// approves Router beforehand) and is recorded here for traceability.
///
/// Updates `total_deposited_cumulative`. Does NOT mint shares or update
/// per-investor state — those are Shares Manager and Position NFT
/// concerns, orchestrated by Router (step 6).
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct ReceiveDeposit<'info> {
    /// Router signer. Must have been delegated authority over `depositor_usdc`
    /// by the depositor (or the depositor signs separately in the same tx).
    pub authority: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        mut,
        seeds = [VAULT_USDC_SEED, &pool_id.to_le_bytes()],
        bump,
        constraint = usdc_vault.key() == vault.usdc_vault @ VaultError::UnauthorizedAuthority,
    )]
    pub usdc_vault: Account<'info, TokenAccount>,

    /// CHECK: the depositor's USDC ATA. Validated by SPL token::transfer.
    #[account(mut)]
    pub depositor_usdc: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
}

pub(crate) fn handler(ctx: Context<ReceiveDeposit>, _pool_id: u64, amount: u64) -> Result<()> {
    require!(amount > 0, VaultError::ZeroDeposit);
    require!(
        ctx.accounts.vault.pause_level != PauseLevel::DepositsOnly
            && ctx.accounts.vault.pause_level != PauseLevel::GuardianPause,
        VaultError::DepositsPaused
    );

    // Transfer USDC into the vault. The depositor (or their delegate
    // Router) signs as the source authority.
    let cpi_accounts = Transfer {
        from: ctx.accounts.depositor_usdc.to_account_info(),
        to: ctx.accounts.usdc_vault.to_account_info(),
        authority: ctx.accounts.authority.to_account_info(),
    };
    let cpi_program = ctx.accounts.token_program.to_account_info();
    token::transfer(CpiContext::new(cpi_program, cpi_accounts), amount)?;

    let vault = &mut ctx.accounts.vault;
    vault.total_deposited_cumulative = vault
        .total_deposited_cumulative
        .checked_add(amount)
        .ok_or(VaultError::MathOverflow)?;

    emit!(DepositReceived {
        pool_id: vault.pool_id,
        amount,
        new_total_deposited: vault.total_deposited_cumulative,
        timestamp: Clock::get()?.unix_timestamp,
    });
    Ok(())
}

#[event]
pub struct DepositReceived {
    pub pool_id: u64,
    pub amount: u64,
    pub new_total_deposited: u64,
    pub timestamp: i64,
}
