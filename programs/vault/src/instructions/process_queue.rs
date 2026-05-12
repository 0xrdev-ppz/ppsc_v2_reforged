use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::errors::VaultError;
use crate::rolling_window::cap_from_bps;
use crate::state::{
    Vault, VaultQueue, VaultWindow, VAULT_QUEUE_SEED, VAULT_SEED, VAULT_USDC_SEED,
    VAULT_WINDOW_SEED,
};

/// Drain one entry from the front of the withdrawal queue. Permissionless
/// (anyone pays the tx fee). If the front entry can be released within
/// the current 24h budget, USDC is transferred and the window is updated;
/// otherwise the call no-ops (caller retries later).
///
/// One entry per call keeps the CU budget predictable. Backends can chain
/// multiple `process_queue` calls in one tx.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct ProcessQueue<'info> {
    /// Anyone — pays the tx fee.
    pub caller: Signer<'info>,

    // Box the large accounts (see withdraw_to.rs for SBF stack-budget rationale).
    #[account(
        mut,
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Box<Account<'info, Vault>>,

    #[account(
        mut,
        seeds = [VAULT_WINDOW_SEED, &pool_id.to_le_bytes()],
        bump = window.bump,
        has_one = vault @ VaultError::UnauthorizedAuthority,
    )]
    pub window: Box<Account<'info, VaultWindow>>,

    #[account(
        mut,
        seeds = [VAULT_QUEUE_SEED, &pool_id.to_le_bytes()],
        bump = queue.bump,
        has_one = vault @ VaultError::UnauthorizedAuthority,
    )]
    pub queue: Box<Account<'info, VaultQueue>>,

    #[account(
        mut,
        seeds = [VAULT_USDC_SEED, &pool_id.to_le_bytes()],
        bump,
        constraint = usdc_vault.key() == vault.usdc_vault @ VaultError::UnauthorizedAuthority,
    )]
    pub usdc_vault: Box<Account<'info, TokenAccount>>,

    /// CHECK: must match the front-of-queue user's USDC ATA. Validated by
    /// SPL token::transfer; if it doesn't match, the transfer fails.
    #[account(mut)]
    pub user_usdc: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessDecision {
    /// Front entry transferred and removed.
    Processed,
    /// Queue empty.
    Empty,
    /// Front entry would still exceed the rate-limit cap; left in place.
    BudgetExceeded,
}

pub(crate) fn handler(
    ctx: Context<ProcessQueue>,
    pool_id: u64,
    tvl: u64,
    rate_limit_bps: u16,
) -> Result<ProcessDecision> {
    let front = ctx.accounts.queue.queue.peek_front();
    let entry = match front {
        Some(e) => e,
        None => return Ok(ProcessDecision::Empty),
    };

    let now = Clock::get()?.unix_timestamp;
    let cap = cap_from_bps(tvl, rate_limit_bps)?;
    if ctx
        .accounts
        .window
        .window
        .would_exceed_limit(now, entry.amount, cap)
    {
        return Ok(ProcessDecision::BudgetExceeded);
    }

    // Budget allows it — release.
    let dequeued = ctx
        .accounts
        .queue
        .queue
        .dequeue()
        .ok_or(VaultError::QueueEmpty)?;
    ctx.accounts.window.window.record_withdrawal(now, dequeued.amount)?;

    let pool_id_le = pool_id.to_le_bytes();
    let bump = ctx.accounts.vault.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[VAULT_SEED, pool_id_le.as_ref(), &[bump]]];

    let cpi_accounts = Transfer {
        from: ctx.accounts.usdc_vault.to_account_info(),
        to: ctx.accounts.user_usdc.to_account_info(),
        authority: ctx.accounts.vault.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(
        ctx.accounts.token_program.to_account_info(),
        cpi_accounts,
        signer_seeds,
    );
    token::transfer(cpi_ctx, dequeued.amount)?;

    let vault = &mut ctx.accounts.vault;
    vault.total_withdrawn_cumulative = vault
        .total_withdrawn_cumulative
        .checked_add(dequeued.amount)
        .ok_or(VaultError::MathOverflow)?;

    emit!(QueueEntryProcessed {
        pool_id: vault.pool_id,
        user: dequeued.user,
        amount: dequeued.amount,
        queued_at: dequeued.queued_at,
        released_at: now,
        remaining_in_queue: ctx.accounts.queue.queue.len() as u16,
    });
    Ok(ProcessDecision::Processed)
}

#[event]
pub struct QueueEntryProcessed {
    pub pool_id: u64,
    pub user: Pubkey,
    pub amount: u64,
    pub queued_at: i64,
    pub released_at: i64,
    pub remaining_in_queue: u16,
}
