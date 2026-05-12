use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::errors::VaultError;
use crate::rolling_window::cap_from_bps;
use crate::state::{
    PauseLevel, UserVelocity, Vault, VaultQueue, VaultWindow, USER_VELOCITY_SEED, VAULT_QUEUE_SEED,
    VAULT_SEED, VAULT_USDC_SEED, VAULT_WINDOW_SEED,
};

/// Withdraw `amount` USDC to `user_usdc`. Enforces the two-layer
/// withdrawal protection from spec §6.2:
///
/// 1. **24h rolling cap** — `cumulative-in-24h + amount ≤ TVL × rate_limit_bps / 10000`
/// 2. **Per-user 1h velocity** — `user's window total + amount ≤ user_balance × 50%`
///
/// If either fails, the withdrawal is enqueued (FIFO) and the caller is
/// notified via the returned `WithdrawDecision`. `process_queue` releases
/// queued withdrawals as the rate-limit window rolls.
///
/// ## Open: TVL / user_balance / rate_limit_bps as parameters
///
/// In v0 these are passed by the caller (Router) rather than read from
/// `shares_state` / `position_data` / `mandate` accounts directly. That's
/// a security shortcut — a compromised Router could inflate TVL and bypass
/// the rate limit. **Closing this is a follow-up before Phase 1.25 D5
/// (Router/Manager devnet)**: the handler will deserialize the three
/// accounts itself and ignore caller-supplied values. The math API in
/// `rolling_window.rs` / `velocity.rs` stays unchanged.
#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct WithdrawTo<'info> {
    /// Router signer.
    pub authority: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED, &pool_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Box<Account<'info, Vault>>,

    // `VaultWindow` (≈1 KB) and `VaultQueue` (≈800 B) are too big to deserialize
    // on the SBF stack (4 KB per-function limit). Box them onto the heap so the
    // handler's stack frame stays within budget.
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

    /// CHECK: the user (recipient). Used as PDA seed for user_velocity.
    pub user: UncheckedAccount<'info>,

    #[account(
        mut,
        seeds = [USER_VELOCITY_SEED, &pool_id.to_le_bytes(), user.key().as_ref()],
        bump = user_velocity.bump,
        has_one = vault @ VaultError::VelocityStateMismatch,
        has_one = user @ VaultError::VelocityStateMismatch,
    )]
    pub user_velocity: Box<Account<'info, UserVelocity>>,

    #[account(
        mut,
        seeds = [VAULT_USDC_SEED, &pool_id.to_le_bytes()],
        bump,
        constraint = usdc_vault.key() == vault.usdc_vault @ VaultError::UnauthorizedAuthority,
    )]
    pub usdc_vault: Box<Account<'info, TokenAccount>>,

    /// CHECK: destination USDC ATA. Validated by SPL token::transfer.
    #[account(mut)]
    pub user_usdc: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token>,
}

/// Result of a `withdraw_to` call. Returned via Anchor's return-value
/// mechanism so Router can decide whether to surface success or "queued"
/// status to the user.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithdrawDecision {
    /// USDC transferred to the user; rate-limit window updated.
    Transferred,
    /// Rate limit or velocity tripped; withdrawal queued for later release.
    Queued,
}

pub(crate) fn handler(
    ctx: Context<WithdrawTo>,
    pool_id: u64,
    amount: u64,
    tvl: u64,
    user_balance: u64,
    rate_limit_bps: u16,
) -> Result<WithdrawDecision> {
    require!(amount > 0, VaultError::ZeroWithdraw);
    require!(
        ctx.accounts.vault.pause_level != PauseLevel::GuardianPause,
        VaultError::WithdrawalsPaused
    );

    let now = Clock::get()?.unix_timestamp;
    let user_key = ctx.accounts.user.key();

    // Layer 1: 24h rolling cap
    let cap = cap_from_bps(tvl, rate_limit_bps)?;
    let rate_limit_exceeded = ctx
        .accounts
        .window
        .window
        .would_exceed_limit(now, amount, cap);

    // Layer 2: per-user velocity (only checked if rate-limit passed —
    // queue once on rate-limit OR enforce velocity even pre-queue?
    // Decision: enforce velocity strictly; queue if EITHER fails).
    if rate_limit_exceeded {
        return queue_and_emit(&mut ctx.accounts.queue, &ctx.accounts.vault, user_key, amount, now);
    }

    // Check-and-record velocity. If it fails, queue (state unchanged).
    let v_result =
        ctx.accounts
            .user_velocity
            .state
            .check_and_record(now, user_balance, amount);
    if v_result.is_err() {
        return queue_and_emit(&mut ctx.accounts.queue, &ctx.accounts.vault, user_key, amount, now);
    }

    // Both layers pass — record in rolling window and transfer.
    ctx.accounts.window.window.record_withdrawal(now, amount)?;

    transfer_to_user(
        &ctx.accounts.token_program,
        &ctx.accounts.usdc_vault,
        &ctx.accounts.user_usdc,
        &ctx.accounts.vault,
        pool_id,
        amount,
    )?;

    let vault = &mut ctx.accounts.vault;
    vault.total_withdrawn_cumulative = vault
        .total_withdrawn_cumulative
        .checked_add(amount)
        .ok_or(VaultError::MathOverflow)?;

    emit!(WithdrawalTransferred {
        pool_id,
        user: user_key,
        amount,
        new_total_withdrawn: vault.total_withdrawn_cumulative,
        timestamp: now,
    });

    Ok(WithdrawDecision::Transferred)
}

fn queue_and_emit(
    queue_acct: &mut Account<VaultQueue>,
    vault_acct: &Account<Vault>,
    user: Pubkey,
    amount: u64,
    now: i64,
) -> Result<WithdrawDecision> {
    queue_acct.queue.enqueue(user, amount, now)?;
    emit!(WithdrawalQueued {
        pool_id: vault_acct.pool_id,
        user,
        amount,
        queue_len: queue_acct.queue.len() as u16,
        timestamp: now,
    });
    Ok(WithdrawDecision::Queued)
}

fn transfer_to_user<'info>(
    token_program: &Program<'info, Token>,
    usdc_vault: &Account<'info, TokenAccount>,
    user_usdc: &UncheckedAccount<'info>,
    vault: &Account<'info, Vault>,
    pool_id: u64,
    amount: u64,
) -> Result<()> {
    let pool_id_le = pool_id.to_le_bytes();
    let bump = vault.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[VAULT_SEED, pool_id_le.as_ref(), &[bump]]];

    let cpi_accounts = Transfer {
        from: usdc_vault.to_account_info(),
        to: user_usdc.to_account_info(),
        authority: vault.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(
        token_program.to_account_info(),
        cpi_accounts,
        signer_seeds,
    );
    token::transfer(cpi_ctx, amount)
}

#[event]
pub struct WithdrawalTransferred {
    pub pool_id: u64,
    pub user: Pubkey,
    pub amount: u64,
    pub new_total_withdrawn: u64,
    pub timestamp: i64,
}

#[event]
pub struct WithdrawalQueued {
    pub pool_id: u64,
    pub user: Pubkey,
    pub amount: u64,
    pub queue_len: u16,
    pub timestamp: i64,
}
