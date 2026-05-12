//! Per-user withdrawal velocity — pure math.
//!
//! Enforces the spec §6.2 layer-2 cap: a single wallet cannot withdraw more
//! than 50% of its own balance within a 1-hour window.
//!
//! ## Tumbling vs rolling
//!
//! v0 uses a **tumbling** 1-hour window (resets at first withdrawal of each
//! hour-bucket relative to the user's first interaction). This is simpler
//! than a per-user ring buffer (no extra storage per user beyond a single
//! counter + a window-start timestamp) and bounds the worst case to roughly
//! double the intended limit (a 40%+40% bypass across a window boundary).
//!
//! Phase 2's anomaly-detection layer (spec §6.2 layer-3) tightens this with
//! global anomaly thresholds, so the tumbling approximation here is OK for
//! v0. **OPEN (plan §7 follow-up):** revisit once a 24h withdrawal history
//! per user becomes useful for the anomaly engine.

// Selective imports — see rolling_window.rs for why we avoid prelude::*.
use anchor_lang::prelude::{borsh, AnchorDeserialize, AnchorSerialize, InitSpace};

use crate::errors::VaultError;

/// Velocity-window length in seconds — 1 hour per spec §6.2.
pub const VELOCITY_WINDOW_SECONDS: i64 = 60 * 60;

/// Maximum velocity cap, in bps of user's own balance.
pub const VELOCITY_MAX_BPS: u16 = 5_000; // 50%

/// Per-(vault, user) tumbling-window state. Lives in its own PDA, written
/// only by the Vault program. Small (24 bytes payload), cheap rent.
#[derive(AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, Debug, Default)]
pub struct VelocityState {
    /// Unix timestamp when the current 1h tumbling window started.
    pub window_start: i64,
    /// Sum of withdrawals during the current window.
    pub amount_in_window: u64,
}

impl VelocityState {
    pub const fn new() -> Self {
        Self {
            window_start: 0,
            amount_in_window: 0,
        }
    }

    /// Check whether `proposed` would exceed the 50%-of-balance cap, and if
    /// it wouldn't, record it. The check and record happen atomically — if
    /// we returned `Ok`, the proposed amount is now counted.
    ///
    /// Tumbles the window if `now - window_start >= VELOCITY_WINDOW_SECONDS`.
    pub fn check_and_record(
        &mut self,
        now: i64,
        user_balance: u64,
        proposed: u64,
    ) -> Result<(), VaultError> {
        if proposed == 0 {
            return Err(VaultError::ZeroWithdraw);
        }
        // Tumble the window if expired, OR initialize on first call
        // (window_start == 0 is the fresh-state sentinel — a Solana
        // timestamp can never be 0 in practice, so this is unambiguous).
        if self.window_start == 0
            || now.saturating_sub(self.window_start) >= VELOCITY_WINDOW_SECONDS
        {
            self.window_start = now;
            self.amount_in_window = 0;
        }
        let cap = velocity_cap(user_balance)?;
        let new_total = self
            .amount_in_window
            .checked_add(proposed)
            .ok_or(VaultError::MathOverflow)?;
        if new_total > cap {
            return Err(VaultError::VelocityExceeded);
        }
        self.amount_in_window = new_total;
        Ok(())
    }
}

/// Compute the per-user velocity cap: `floor(user_balance * 50% / 100%)`.
/// Zero balance → zero cap (any withdrawal rejected).
pub fn velocity_cap(user_balance: u64) -> Result<u64, VaultError> {
    let num = (user_balance as u128)
        .checked_mul(VELOCITY_MAX_BPS as u128)
        .ok_or(VaultError::MathOverflow)?;
    let cap = num / 10_000u128;
    if cap > u64::MAX as u128 {
        return Err(VaultError::MathOverflow);
    }
    Ok(cap as u64)
}

/// Compute a user's current USDC-equivalent balance from their shares and
/// the pool's aggregate state.
///
/// `balance = (user_shares × total_assets) / total_shares`
///
/// Uses u128 for the intermediate product so we don't overflow at high TVL.
/// Returns 0 if `total_shares == 0` (treat as empty pool — caller can refuse).
pub fn compute_user_balance(
    user_shares: u64,
    total_shares: u64,
    total_assets: u64,
) -> Result<u64, VaultError> {
    if total_shares == 0 {
        return Ok(0);
    }
    let numerator = (user_shares as u128)
        .checked_mul(total_assets as u128)
        .ok_or(VaultError::MathOverflow)?;
    let result = numerator / (total_shares as u128);
    if result > u64::MAX as u128 {
        return Err(VaultError::MathOverflow);
    }
    Ok(result as u64)
}

// =====================================================================
// Tests
// =====================================================================
#[cfg(test)]
mod tests {
    use super::*;

    // ---- velocity_cap ----

    #[test]
    fn velocity_cap_is_half_balance() {
        assert_eq!(velocity_cap(1_000_000_000).unwrap(), 500_000_000);
    }

    #[test]
    fn velocity_cap_zero_balance_zero_cap() {
        assert_eq!(velocity_cap(0).unwrap(), 0);
    }

    #[test]
    fn velocity_cap_max_u64_doesnt_overflow() {
        // u64::MAX × 5000 / 10000 = u64::MAX / 2, fits in u64
        let cap = velocity_cap(u64::MAX).unwrap();
        assert!(cap > 0 && cap <= u64::MAX);
    }

    // ---- compute_user_balance ----

    #[test]
    fn user_balance_proportional() {
        // user has 10% of supply, pool has 1000 USDC ⇒ balance = 100 USDC
        let b = compute_user_balance(100, 1000, 1000).unwrap();
        assert_eq!(b, 100);
    }

    #[test]
    fn user_balance_empty_pool_returns_zero() {
        assert_eq!(compute_user_balance(0, 0, 0).unwrap(), 0);
    }

    #[test]
    fn user_balance_overflow_caught() {
        let err = compute_user_balance(u64::MAX, 1, u64::MAX).unwrap_err();
        assert_eq!(err, VaultError::MathOverflow);
    }

    // ---- VelocityState ----

    #[test]
    fn first_withdrawal_under_cap_succeeds_and_records() {
        let mut v = VelocityState::new();
        let user_balance = 1_000;
        v.check_and_record(100, user_balance, 400).unwrap();
        assert_eq!(v.amount_in_window, 400);
        assert_eq!(v.window_start, 100);
    }

    #[test]
    fn withdrawal_exactly_at_cap_succeeds() {
        let mut v = VelocityState::new();
        v.check_and_record(100, 1_000, 500).unwrap();
        assert_eq!(v.amount_in_window, 500);
    }

    #[test]
    fn cumulative_within_window_above_cap_fails() {
        let mut v = VelocityState::new();
        v.check_and_record(100, 1_000, 400).unwrap();
        // Second withdraw within 1h: 400 + 200 = 600 > 500 cap
        let err = v.check_and_record(200, 1_000, 200).unwrap_err();
        assert_eq!(err, VaultError::VelocityExceeded);
        // State should NOT be updated on failure
        assert_eq!(v.amount_in_window, 400);
    }

    #[test]
    fn window_resets_after_one_hour() {
        let mut v = VelocityState::new();
        v.check_and_record(100, 1_000, 500).unwrap();
        // Exactly 1h later: window tumbles
        v.check_and_record(100 + VELOCITY_WINDOW_SECONDS, 1_000, 500).unwrap();
        assert_eq!(v.amount_in_window, 500);
        assert_eq!(v.window_start, 100 + VELOCITY_WINDOW_SECONDS);
    }

    #[test]
    fn within_window_just_under_one_hour_no_reset() {
        let mut v = VelocityState::new();
        v.check_and_record(100, 1_000, 500).unwrap();
        // 1 second before the window expires: still in the same window
        let err = v
            .check_and_record(100 + VELOCITY_WINDOW_SECONDS - 1, 1_000, 1)
            .unwrap_err();
        assert_eq!(err, VaultError::VelocityExceeded);
    }

    #[test]
    fn zero_balance_rejects_any_withdraw() {
        let mut v = VelocityState::new();
        let err = v.check_and_record(100, 0, 1).unwrap_err();
        assert_eq!(err, VaultError::VelocityExceeded);
    }

    #[test]
    fn zero_proposed_rejected() {
        let mut v = VelocityState::new();
        let err = v.check_and_record(100, 1_000, 0).unwrap_err();
        assert_eq!(err, VaultError::ZeroWithdraw);
    }

    #[test]
    fn tumbling_window_allows_40_plus_40_across_boundary() {
        // The known limitation of tumbling-window approximation:
        // 40% just before boundary + 40% just after = 80% within ~1 second.
        // Test this as documented behavior so it surfaces in code review.
        let mut v = VelocityState::new();
        let user_balance = 1_000;
        v.check_and_record(100, user_balance, 400).unwrap();
        // Just-over the 1h boundary: window tumbles, allowing another 50%
        v.check_and_record(100 + VELOCITY_WINDOW_SECONDS, user_balance, 400)
            .unwrap();
        // Total in ~1h: 800 = 80% of balance. Tumbling allows it.
        // Phase 2's anomaly engine catches this pattern.
    }
}
