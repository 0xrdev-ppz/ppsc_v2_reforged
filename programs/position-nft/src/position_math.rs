//! Pure-math primitives for per-investor position accounting.
//!
//! Owns the formulas that govern how a single investor's position
//! evolves across deposits, withdraws, and yield collection. No Anchor
//! types, no SPL types, no state — testable in milliseconds with
//! `cargo test -p position-nft`.
//!
//! Spec: `documents/smart-contracts.md` §3.5 (Position NFT metadata) and
//! §3.6 (yield-entry-point semantics).
//!
//! Key invariants the math must preserve:
//!
//! - **Yield Entry Point** is the share-value-scaled snapshot at the
//!   moment of the user's last interaction. Pending yield is
//!   `(current_share_value - entry_point) × shares / SCALE`. This
//!   mirrors the standard ERC-4626 yield-since-entry pattern and is
//!   what prevents new depositors from claiming pre-entry yield.
//! - On a **subsequent deposit** the entry point shifts to the
//!   share-weighted average of the existing entry and the current
//!   share value. Without this, a deposit during high NAV would let
//!   the holder effectively re-set their entry point lower and claim
//!   yield that already accrued.
//! - On a **partial withdraw** the entry point is unchanged — we are
//!   not collecting yield, just shrinking the position proportionally.
//! - Pending yield can never be negative. A draw-down (NAV below the
//!   recorded entry point) returns 0, not an error.
//!
//! Rounding: all "down" — favors the vault on outflows.

use crate::errors::PositionError;

/// Same SCALE used by `shares::math::share_value_scaled` (10^9). Kept
/// duplicated rather than imported so this crate stays free of any
/// dep on the shares crate, which keeps it independently auditable.
pub const SHARE_VALUE_SCALE: u128 = 1_000_000_000;

/// Compute the share-weighted-average entry point after a new deposit.
///
/// `existing_shares = 0` ⇒ returns `current_share_value` (pure first
/// deposit). Otherwise:
///
/// ```text
/// entry_new = (existing_shares × existing_entry + new_shares × current_share_value)
///           / (existing_shares + new_shares)
/// ```
///
/// Returns `Err(MathOverflow)` on intermediate overflow.
pub fn compute_weighted_entry_point(
    existing_shares: u64,
    existing_entry: u64,
    new_shares: u64,
    current_share_value: u64,
) -> Result<u64, PositionError> {
    if existing_shares == 0 {
        return Ok(current_share_value);
    }
    if new_shares == 0 {
        return Ok(existing_entry);
    }
    let lhs = (existing_shares as u128)
        .checked_mul(existing_entry as u128)
        .ok_or(PositionError::MathOverflow)?;
    let rhs = (new_shares as u128)
        .checked_mul(current_share_value as u128)
        .ok_or(PositionError::MathOverflow)?;
    let numerator = lhs.checked_add(rhs).ok_or(PositionError::MathOverflow)?;
    let denominator = (existing_shares as u128)
        .checked_add(new_shares as u128)
        .ok_or(PositionError::MathOverflow)?;
    let result = numerator / denominator;
    if result > u64::MAX as u128 {
        return Err(PositionError::MathOverflow);
    }
    Ok(result as u64)
}

/// Compute the pending yield (in asset base units) the position can claim.
///
/// `pending = (current_share_value - entry_point) × shares / SCALE`,
/// floored at 0 if `current_share_value < entry_point` (draw-down).
pub fn compute_pending_yield(
    shares: u64,
    current_share_value: u64,
    entry_point: u64,
) -> Result<u64, PositionError> {
    if current_share_value <= entry_point {
        return Ok(0);
    }
    let delta = (current_share_value - entry_point) as u128;
    let numerator = delta
        .checked_mul(shares as u128)
        .ok_or(PositionError::MathOverflow)?;
    let pending = numerator / SHARE_VALUE_SCALE;
    if pending > u64::MAX as u128 {
        return Err(PositionError::MathOverflow);
    }
    Ok(pending as u64)
}

/// Snapshot of the immutable inputs and mutable position fields needed
/// by the apply_* helpers. Lets the handlers stay thin and the math
/// stay pure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionSnapshot {
    pub shares: u64,
    pub principal_deposited: u64,
    pub yield_entry_point: u64,
}

/// Result of an increment (additional deposit on an existing position).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IncrementResult {
    pub shares: u64,
    pub principal_deposited: u64,
    pub yield_entry_point: u64,
}

/// Apply an additional deposit. Updates shares, principal, and the
/// share-weighted entry point.
pub fn apply_increment(
    pos: PositionSnapshot,
    new_shares: u64,
    deposit_amount: u64,
    current_share_value: u64,
) -> Result<IncrementResult, PositionError> {
    if new_shares == 0 {
        return Err(PositionError::ZeroIncrement);
    }
    let total_shares = pos
        .shares
        .checked_add(new_shares)
        .ok_or(PositionError::MathOverflow)?;
    let total_principal = pos
        .principal_deposited
        .checked_add(deposit_amount)
        .ok_or(PositionError::MathOverflow)?;
    let new_entry = compute_weighted_entry_point(
        pos.shares,
        pos.yield_entry_point,
        new_shares,
        current_share_value,
    )?;
    Ok(IncrementResult {
        shares: total_shares,
        principal_deposited: total_principal,
        yield_entry_point: new_entry,
    })
}

/// Result of a partial decrement (withdraw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecrementResult {
    pub shares: u64,
    pub principal_deposited: u64,
    pub yield_entry_point: u64,
}

/// Apply a partial withdraw. Decrements shares and principal; leaves
/// the entry point unchanged (yield is not being collected here).
///
/// `principal_out` is the principal portion of the withdraw as
/// computed by Shares Manager — the caller threads it through so the
/// principal/yield split stays consistent with the pool-level books.
pub fn apply_decrement(
    pos: PositionSnapshot,
    shares_burned: u64,
    principal_out: u64,
) -> Result<DecrementResult, PositionError> {
    if shares_burned == 0 {
        return Err(PositionError::ZeroDecrement);
    }
    if shares_burned > pos.shares {
        return Err(PositionError::DecrementExceedsBalance);
    }
    let new_shares = pos.shares - shares_burned;
    let new_principal = pos
        .principal_deposited
        .checked_sub(principal_out)
        .ok_or(PositionError::PrincipalUnderflow)?;
    Ok(DecrementResult {
        shares: new_shares,
        principal_deposited: new_principal,
        yield_entry_point: pos.yield_entry_point,
    })
}

/// True iff a full withdraw was requested (shares_burned == position.shares).
/// Caller uses this to decide whether to burn the asset and close the
/// PositionData account vs. just decrement.
pub fn is_full_withdraw(pos: PositionSnapshot, shares_burned: u64) -> bool {
    shares_burned == pos.shares
}

// =====================================================================
// Tests
//
// Per CLAUDE.md §10 (TDD), every public function above has tests for
// happy path, every input boundary, every error variant, and the
// cross-runtime invariants documented in module-level docs.
// =====================================================================
#[cfg(test)]
mod tests {
    use super::*;

    fn snap(shares: u64, principal: u64, entry: u64) -> PositionSnapshot {
        PositionSnapshot {
            shares,
            principal_deposited: principal,
            yield_entry_point: entry,
        }
    }

    // ---- compute_weighted_entry_point ----

    #[test]
    fn weighted_entry_first_deposit_returns_current_share_value() {
        let result = compute_weighted_entry_point(0, 0, 100, 1_500_000_000).unwrap();
        assert_eq!(result, 1_500_000_000);
    }

    #[test]
    fn weighted_entry_no_new_shares_returns_existing() {
        let result = compute_weighted_entry_point(100, 1_000_000_000, 0, 9_999).unwrap();
        assert_eq!(result, 1_000_000_000);
    }

    #[test]
    fn weighted_entry_subsequent_deposit_at_higher_nav_lifts_entry() {
        // 100 shares at entry=1.0, 100 new shares at current=1.2 → entry=1.1
        let result = compute_weighted_entry_point(100, 1_000_000_000, 100, 1_200_000_000).unwrap();
        assert_eq!(result, 1_100_000_000);
    }

    #[test]
    fn weighted_entry_smaller_new_deposit_lifts_entry_proportionally() {
        // 1000 shares at entry=1.0, 100 new shares at current=2.0 → entry≈1.0909
        let result = compute_weighted_entry_point(1000, 1_000_000_000, 100, 2_000_000_000).unwrap();
        let expected_low = 1_090_000_000u64;
        let expected_high = 1_092_000_000u64;
        assert!(
            (expected_low..=expected_high).contains(&result),
            "got {}",
            result
        );
    }

    #[test]
    fn weighted_entry_overflow_caught() {
        // The u128 intermediate can hold u64 × u64 = (2^64 - 1)^2 = 2^128 -
        // 2^65 + 1, which is ≈ u128::MAX with headroom — so `lhs` and `rhs`
        // each individually fit. The overflow path that *can* fire is
        // `lhs + rhs` when both products are near u128::MAX. Drive all four
        // inputs to u64::MAX so both products land just below u128::MAX and
        // their sum overflows.
        let err =
            compute_weighted_entry_point(u64::MAX, u64::MAX, u64::MAX, u64::MAX).unwrap_err();
        assert_eq!(err, PositionError::MathOverflow);
    }

    // ---- compute_pending_yield ----

    #[test]
    fn pending_yield_zero_when_at_entry() {
        let y = compute_pending_yield(1_000_000, 1_000_000_000, 1_000_000_000).unwrap();
        assert_eq!(y, 0);
    }

    #[test]
    fn pending_yield_zero_when_below_entry_no_negative_claim() {
        let y = compute_pending_yield(1_000_000, 950_000_000, 1_000_000_000).unwrap();
        assert_eq!(y, 0, "drawdown must not yield negative or wrap");
    }

    #[test]
    fn pending_yield_proportional_to_growth() {
        // entry=1.0, current=1.1 (10% growth), shares=1_000_000
        // pending = (0.1) × 1e6 / 1 = 100_000 asset units
        let y = compute_pending_yield(1_000_000, 1_100_000_000, 1_000_000_000).unwrap();
        assert_eq!(y, 100_000);
    }

    #[test]
    fn pending_yield_overflow_caught() {
        let err = compute_pending_yield(u64::MAX, u64::MAX, 0).unwrap_err();
        assert_eq!(err, PositionError::MathOverflow);
    }

    // ---- apply_increment ----

    #[test]
    fn increment_first_time_initializes_entry_to_current() {
        let r = apply_increment(snap(0, 0, 0), 1_000_000, 100, 1_500_000_000).unwrap();
        assert_eq!(r.shares, 1_000_000);
        assert_eq!(r.principal_deposited, 100);
        assert_eq!(r.yield_entry_point, 1_500_000_000);
    }

    #[test]
    fn increment_subsequent_aggregates_principal_and_lifts_entry() {
        let pos = snap(1_000_000, 100, 1_000_000_000);
        let r = apply_increment(pos, 1_000_000, 200, 1_200_000_000).unwrap();
        assert_eq!(r.shares, 2_000_000);
        assert_eq!(r.principal_deposited, 300);
        assert_eq!(r.yield_entry_point, 1_100_000_000);
    }

    #[test]
    fn increment_zero_shares_rejected() {
        let err = apply_increment(snap(100, 100, 0), 0, 50, 1_000_000_000).unwrap_err();
        assert_eq!(err, PositionError::ZeroIncrement);
    }

    #[test]
    fn increment_principal_overflow_caught() {
        let pos = snap(1, 1, 0);
        let err = apply_increment(pos, 1, u64::MAX, 1).unwrap_err();
        assert_eq!(err, PositionError::MathOverflow);
    }

    // ---- apply_decrement ----

    #[test]
    fn decrement_partial_keeps_entry_unchanged() {
        let pos = snap(1_000_000, 1000, 1_100_000_000);
        let r = apply_decrement(pos, 500_000, 500).unwrap();
        assert_eq!(r.shares, 500_000);
        assert_eq!(r.principal_deposited, 500);
        assert_eq!(r.yield_entry_point, 1_100_000_000);
    }

    #[test]
    fn decrement_full_zeros_shares() {
        let pos = snap(1_000_000, 1000, 1_100_000_000);
        let r = apply_decrement(pos, 1_000_000, 1000).unwrap();
        assert_eq!(r.shares, 0);
        assert_eq!(r.principal_deposited, 0);
    }

    #[test]
    fn decrement_zero_shares_rejected() {
        let err = apply_decrement(snap(100, 100, 0), 0, 0).unwrap_err();
        assert_eq!(err, PositionError::ZeroDecrement);
    }

    #[test]
    fn decrement_above_balance_rejected() {
        let err = apply_decrement(snap(100, 100, 0), 101, 50).unwrap_err();
        assert_eq!(err, PositionError::DecrementExceedsBalance);
    }

    #[test]
    fn decrement_principal_underflow_rejected() {
        let pos = snap(100, 50, 0);
        let err = apply_decrement(pos, 50, 100).unwrap_err();
        assert_eq!(err, PositionError::PrincipalUnderflow);
    }

    // ---- is_full_withdraw ----

    #[test]
    fn is_full_withdraw_true_when_shares_burned_equals_balance() {
        assert!(is_full_withdraw(snap(1_000_000, 100, 0), 1_000_000));
        assert!(!is_full_withdraw(snap(1_000_000, 100, 0), 999_999));
    }

    // ---- Adversarial / cross-invariant tests ----

    #[test]
    fn deposit_then_yield_then_withdraw_credits_user_with_growth() {
        // Step 1: user deposits 100 USDC at NAV=1.0, gets 1M shares
        let pos = apply_increment(snap(0, 0, 0), 1_000_000, 100, 1_000_000_000).unwrap();
        let pos = snap(pos.shares, pos.principal_deposited, pos.yield_entry_point);

        // Step 2: pool grows 10% — share value now 1.1
        let pending = compute_pending_yield(pos.shares, 1_100_000_000, pos.yield_entry_point).unwrap();
        assert_eq!(pending, 100_000); // 0.1 × 1M / 1 = 100_000 base units = 0.1 USDC?
        // Actually: 100 USDC = 100_000_000 base units (6 decimals).
        // 1M shares × 0.1 / SCALE = 1_000_000 × 100_000_000 / 1_000_000_000 = 100_000.
        // That's 0.1 USDC of yield. Hmm — let me check: 100 USDC at 10% yield = 10 USDC.
        // 10 USDC = 10_000_000 base units. So pending should be 10_000_000.
        // The mismatch is because 1M shares is way too few for a 100 USDC deposit at NAV=1.0.
        // The Shares Manager mints shares = amount × VIRTUAL_OFFSET; for amount=100_000_000 and offset=1000, shares=1e11.
        // For our isolated math test we just verify proportionality, not the cross-program math.

        // Step 3: user withdraws all
        let r = apply_decrement(pos, 1_000_000, 100).unwrap();
        assert_eq!(r.shares, 0);
    }

    #[test]
    fn second_deposit_after_yield_does_not_let_user_claim_pre_entry_yield() {
        // User A deposits at NAV=1.0
        let pos = apply_increment(snap(0, 0, 0), 1_000_000, 100, 1_000_000_000).unwrap();
        // NAV doubles to 2.0 — user A has 1.0 of pending yield per share
        let yield_before_second = compute_pending_yield(pos.shares, 2_000_000_000, pos.yield_entry_point).unwrap();
        // User A deposits another 100 USDC at NAV=2.0 — entry shifts to weighted average
        let pos2 = apply_increment(
            snap(pos.shares, pos.principal_deposited, pos.yield_entry_point),
            500_000, // different mint amount because NAV doubled
            100,
            2_000_000_000,
        )
        .unwrap();
        // Now NAV stays at 2.0; pending yield should still equal the pre-existing yield
        // (the new deposit hasn't accrued any yet)
        let yield_after_second = compute_pending_yield(
            pos2.shares,
            2_000_000_000,
            pos2.yield_entry_point,
        )
        .unwrap();
        // Pending yield should be ≈ what it was before the new deposit.
        // (Total shares grew, but the weighted entry shifted to absorb the
        // pre-existing yield share-by-share.)
        assert!(
            yield_after_second >= yield_before_second
                && yield_after_second <= yield_before_second + 1,
            "before={}, after={} — entry-point shift must preserve pre-existing yield exactly",
            yield_before_second,
            yield_after_second
        );
    }
}
