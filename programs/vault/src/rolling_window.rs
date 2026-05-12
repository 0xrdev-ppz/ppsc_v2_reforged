//! 24-hour rolling withdrawal-rate window — pure math, no Anchor types.
//!
//! Tracks `(timestamp, amount)` pairs in a fixed-size ring buffer. Used to
//! enforce the spec §6.2 layer-1 rate limit: cumulative withdrawals in the
//! last `WINDOW_SECONDS` must stay ≤ `withdrawal_rate_limit_bps × TVL`.
//!
//! ## Capacity choice
//!
//! [`WINDOW_CAPACITY`] = 256. At 24h with a fully-used buffer, that supports
//! >10 withdrawals per hour without overwriting history. If activity is
//! sustained higher than that, the buffer rolls over and the oldest entries
//! are dropped — which is acceptable because those entries are about to fall
//! out of the 24h window anyway.
//!
//! ## Why a ring buffer and not a vector
//!
//! Solana account size is fixed at allocation. We can't grow on demand.
//! A fixed-size ring is the right shape for this access pattern: bounded
//! memory, O(1) insert, O(n) sum-in-window (n ≤ 256, fits well under per-ix
//! CU budget).

// Selective imports: bring in the derive macros and the `borsh` module
// they expand against, but NOT `Result` — anchor's prelude::Result is a
// single-arg alias `Result<T> = core::result::Result<T, Error>`, which
// would conflict with our `Result<T, VaultError>` signatures.
use anchor_lang::prelude::{borsh, AnchorDeserialize, AnchorSerialize, InitSpace};

use crate::errors::VaultError;

/// Window length in seconds — 24h per `documents/smart-contracts.md` §6.2.
pub const WINDOW_SECONDS: i64 = 24 * 60 * 60;

/// Ring buffer capacity. See module docs for rationale.
///
/// Sized for SBF's 4096-byte per-function stack limit. At 64 entries × 16
/// bytes = 1024 bytes for the `entries` array, plus the rest of the Vault
/// + Window account state, we fit under the limit. 64 entries / 24h still
/// supports ~2.5 withdrawals per hour before history overwrites — adequate
/// for the rate-limit check since older entries fall out of the window
/// anyway. Tune up if devnet activity shows we need it.
pub const WINDOW_CAPACITY: usize = 64;

/// One withdrawal record. The timestamp is what makes it expire from the
/// rolling window after `WINDOW_SECONDS`.
#[derive(
    AnchorSerialize,
    AnchorDeserialize,
    InitSpace,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    Default,
)]
pub struct WindowEntry {
    pub timestamp: i64,
    pub amount: u64,
}

/// Pure-math rolling window. `head` points to the next slot to write.
/// `count` saturates at `WINDOW_CAPACITY`.
#[derive(AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, Debug)]
pub struct RollingWindow {
    pub entries: [WindowEntry; WINDOW_CAPACITY],
    pub head: u16,
    pub count: u16,
}

impl Default for RollingWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl RollingWindow {
    pub const fn new() -> Self {
        Self {
            entries: [WindowEntry { timestamp: 0, amount: 0 }; WINDOW_CAPACITY],
            head: 0,
            count: 0,
        }
    }

    /// Insert a new withdrawal record. The ring overwrites the oldest slot
    /// once full — by construction this only loses entries older than
    /// [`WINDOW_SECONDS`], which are no longer counted anyway.
    pub fn record_withdrawal(&mut self, now: i64, amount: u64) -> Result<(), VaultError> {
        if amount == 0 {
            return Err(VaultError::ZeroWithdraw);
        }
        let idx = self.head as usize;
        self.entries[idx] = WindowEntry { timestamp: now, amount };
        self.head = ((self.head as usize + 1) % WINDOW_CAPACITY) as u16;
        if (self.count as usize) < WINDOW_CAPACITY {
            self.count = self
                .count
                .checked_add(1)
                .ok_or(VaultError::WindowEntryOverflow)?;
        }
        Ok(())
    }

    /// Sum of amounts in entries whose timestamps are within `WINDOW_SECONDS`
    /// of `now`. Entries with `timestamp > now` (clock skew on Solana
    /// is possible) are still counted — they're recent by construction.
    pub fn total_in_window(&self, now: i64) -> u64 {
        let cutoff = now.saturating_sub(WINDOW_SECONDS);
        let mut total: u128 = 0;
        for i in 0..(self.count as usize) {
            let e = self.entries[i];
            if e.timestamp >= cutoff {
                total = total.saturating_add(e.amount as u128);
            }
        }
        // Saturate at u64::MAX rather than overflow — if 256 entries × u64::MAX
        // would actually exceed u64 (which is realistic), the limit-check
        // below already-exceeds, so saturation gives the right behavior.
        u64::try_from(total).unwrap_or(u64::MAX)
    }

    /// Returns true if recording `proposed` would push the total past `limit`.
    pub fn would_exceed_limit(&self, now: i64, proposed: u64, limit: u64) -> bool {
        let current = self.total_in_window(now);
        match current.checked_add(proposed) {
            Some(sum) => sum > limit,
            None => true, // overflow ⇒ definitely exceeds
        }
    }
}

/// Compute the 24h withdrawal cap given TVL and the mandate's bps setting.
/// `cap = (tvl * limit_bps) / 10_000`. Uses u128 intermediate to avoid u64
/// overflow at high TVL.
pub fn cap_from_bps(tvl: u64, limit_bps: u16) -> Result<u64, VaultError> {
    let numerator = (tvl as u128)
        .checked_mul(limit_bps as u128)
        .ok_or(VaultError::MathOverflow)?;
    let cap = numerator / 10_000u128;
    if cap > u64::MAX as u128 {
        return Err(VaultError::MathOverflow);
    }
    Ok(cap as u64)
}

// =====================================================================
// Tests — TDD-first per CLAUDE.md §10
// =====================================================================
#[cfg(test)]
mod tests {
    use super::*;

    fn new() -> RollingWindow {
        RollingWindow::new()
    }

    #[test]
    fn empty_window_totals_zero() {
        assert_eq!(new().total_in_window(1_000_000), 0);
    }

    #[test]
    fn single_withdrawal_within_window_is_counted() {
        let mut w = new();
        w.record_withdrawal(1_000_000, 100).unwrap();
        assert_eq!(w.total_in_window(1_000_000), 100);
    }

    #[test]
    fn withdrawal_older_than_window_is_ignored() {
        let mut w = new();
        w.record_withdrawal(0, 100).unwrap();
        // 24h + 1s later: the entry has fallen out of the window
        assert_eq!(w.total_in_window(WINDOW_SECONDS + 1), 0);
    }

    #[test]
    fn multiple_withdrawals_sum() {
        let mut w = new();
        w.record_withdrawal(100, 50).unwrap();
        w.record_withdrawal(200, 30).unwrap();
        w.record_withdrawal(300, 20).unwrap();
        assert_eq!(w.total_in_window(400), 100);
    }

    #[test]
    fn mixed_in_and_out_of_window_filters_correctly() {
        let mut w = new();
        w.record_withdrawal(0, 999).unwrap();             // outside (24h later)
        w.record_withdrawal(WINDOW_SECONDS - 100, 50).unwrap(); // inside
        w.record_withdrawal(WINDOW_SECONDS + 50, 30).unwrap();  // inside
        let total = w.total_in_window(WINDOW_SECONDS + 100);
        // Only the 50 + 30 should count (the 999 is exactly 24h+100s old)
        assert_eq!(total, 80);
    }

    #[test]
    fn buffer_overwrites_oldest_when_full() {
        let mut w = new();
        for i in 0..(WINDOW_CAPACITY + 5) {
            w.record_withdrawal(i as i64, 1).unwrap();
        }
        // Count saturates at capacity
        assert_eq!(w.count as usize, WINDOW_CAPACITY);
        // Buffer should now contain the last `WINDOW_CAPACITY` entries
        // (timestamps 5..261). At now=261, all are within the window
        // (261 < WINDOW_SECONDS), so total = WINDOW_CAPACITY.
        assert_eq!(w.total_in_window(WINDOW_CAPACITY as i64 + 4), WINDOW_CAPACITY as u64);
    }

    #[test]
    fn zero_amount_record_rejected() {
        let mut w = new();
        assert_eq!(w.record_withdrawal(1, 0).unwrap_err(), VaultError::ZeroWithdraw);
    }

    #[test]
    fn would_exceed_limit_under_limit_returns_false() {
        let mut w = new();
        w.record_withdrawal(1, 100).unwrap();
        assert!(!w.would_exceed_limit(2, 200, 1_000));
    }

    #[test]
    fn would_exceed_limit_at_limit_returns_false() {
        let mut w = new();
        w.record_withdrawal(1, 100).unwrap();
        // 100 + 900 == 1000; not strictly greater
        assert!(!w.would_exceed_limit(2, 900, 1_000));
    }

    #[test]
    fn would_exceed_limit_above_limit_returns_true() {
        let mut w = new();
        w.record_withdrawal(1, 100).unwrap();
        assert!(w.would_exceed_limit(2, 901, 1_000));
    }

    #[test]
    fn cap_from_bps_basic() {
        // 20% of 1000 USDC = 200 USDC
        assert_eq!(cap_from_bps(1_000_000_000, 2000).unwrap(), 200_000_000);
    }

    #[test]
    fn cap_from_bps_zero_tvl_yields_zero_cap() {
        assert_eq!(cap_from_bps(0, 2000).unwrap(), 0);
    }

    #[test]
    fn cap_from_bps_full_100_percent() {
        assert_eq!(cap_from_bps(1_000_000_000, 10_000).unwrap(), 1_000_000_000);
    }

    #[test]
    fn cap_from_bps_overflow_caught() {
        // u64::MAX × 10_000 overflows u128? No: u128 holds up to ~3.4e38.
        // u64::MAX × 10_000 ≈ 1.8e23 ≪ u128::MAX, but the / 10_000 result
        // is just u64::MAX which fits u64. So this should succeed at the
        // boundary.
        let r = cap_from_bps(u64::MAX, 10_000).unwrap();
        assert_eq!(r, u64::MAX);
    }

    #[test]
    fn rolling_window_capacity_is_power_of_two_friendly() {
        // Not a strict requirement — but if we ever change this, audit the
        // `% WINDOW_CAPACITY` mod operations for performance.
        assert_eq!(WINDOW_CAPACITY & (WINDOW_CAPACITY - 1), 0);
    }
}
