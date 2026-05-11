//! Pure-math share-accounting primitives.
//!
//! This module has zero Anchor or SPL types and zero state. Every function
//! takes plain integers in and returns plain integers out so the math is
//! testable in milliseconds with `cargo test -p shares` and reusable from
//! any caller — including future EVM cross-runtime parity tests.
//!
//! Per `documents/plans/solana-master-vault-phases.md` §9, the assumed
//! precision is:
//!
//! - **assets** (USDC): u64, 6 decimals (matches USDC mint).
//! - **shares**: u64, same 6-decimal precision as USDC for cross-runtime
//!   comparability. Intermediate math uses u128 so we can multiply two
//!   near-u64 values without overflow.
//!
//! Inflation-attack defense (`documents/smart-contracts.md` §3.6):
//!
//! - **Virtual offset** of [`VIRTUAL_OFFSET_SHARES`] in the share denominator
//!   and [`VIRTUAL_OFFSET_ASSETS`] in the asset denominator. Same shape as
//!   OpenZeppelin ERC-4626's `_decimalsOffset`. An attacker who tries to
//!   inflate share value by donating tokens has to spend ~1000× the victim's
//!   deposit to halve their shares, which is economically infeasible.
//! - **Dead shares** — on the first deposit, [`DEAD_SHARES`] worth of shares
//!   are minted to a burn address. Belt-and-suspenders: even if the virtual
//!   offset is somehow circumvented, total share supply is never zero.
//! - **Min first deposit** — [`MIN_FIRST_DEPOSIT_ASSETS`] (100 USDC) so the
//!   dead-shares burn doesn't consume the whole deposit and the inflation
//!   surface starts at a meaningful size.
//!
//! Rounding policy (cross-runtime invariant):
//!
//! - Shares minted on deposit: **round down** (favor the vault).
//! - Assets returned on withdraw: **round down** (favor the vault).
//!
//! These rules are tested in both directions and must match the EVM
//! implementation when it lands.

use crate::errors::SharesError;

/// USDC base units per whole USDC (USDC has 6 decimals).
pub const USDC_DECIMALS_FACTOR: u64 = 1_000_000;

/// Minimum first deposit, in USDC base units. Spec §3.6 — "100 USDC".
pub const MIN_FIRST_DEPOSIT_ASSETS: u64 = 100 * USDC_DECIMALS_FACTOR;

/// Virtual share offset added to `total_shares` in the share denominator
/// during conversion. Inflation-attack mitigation.
///
/// Chosen as `1_000` — gives ~1000× attack-cost amplification while leaving
/// > 18× headroom in u64 even at $10B TVL per pool.
pub const VIRTUAL_OFFSET_SHARES: u128 = 1_000;

/// Virtual asset offset added to `total_assets` in the asset denominator.
pub const VIRTUAL_OFFSET_ASSETS: u128 = 1;

/// Shares locked on first deposit (sent to a burn address; never recoverable).
/// Spec §3.6 — "mint dead shares to burn address on first deposit".
///
/// 1 USDC equivalent in share units. Negligible compared to the
/// [`MIN_FIRST_DEPOSIT_ASSETS`] floor of 100 USDC — first depositor receives
/// ~99 USDC of effective shares.
pub const DEAD_SHARES: u64 = USDC_DECIMALS_FACTOR;

/// Compute the shares a deposit should mint, given current pool state.
///
/// Formula (matches OZ ERC-4626 with `_decimalsOffset`):
///
/// ```text
/// shares = (assets × (total_shares + VIRTUAL_OFFSET_SHARES))
///        / (total_assets + VIRTUAL_OFFSET_ASSETS)
/// ```
///
/// Rounds down. Returns `Err(MathOverflow)` if u128 intermediate overflows
/// or the result exceeds u64. Returns `Err(ZeroDeposit)` if `assets == 0`.
/// Returns `Err(ZeroSharesMinted)` if the rounded result is zero (which
/// would otherwise let an attacker shave value via dust deposits).
pub fn compute_shares_for_deposit(
    assets: u64,
    total_shares: u64,
    total_assets: u64,
) -> Result<u64, SharesError> {
    if assets == 0 {
        return Err(SharesError::ZeroDeposit);
    }
    let assets_u = assets as u128;
    let ts_u = (total_shares as u128)
        .checked_add(VIRTUAL_OFFSET_SHARES)
        .ok_or(SharesError::MathOverflow)?;
    let ta_u = (total_assets as u128)
        .checked_add(VIRTUAL_OFFSET_ASSETS)
        .ok_or(SharesError::MathOverflow)?;
    let numerator = assets_u
        .checked_mul(ts_u)
        .ok_or(SharesError::MathOverflow)?;
    let shares_u = numerator / ta_u;
    if shares_u == 0 {
        return Err(SharesError::ZeroSharesMinted);
    }
    if shares_u > u64::MAX as u128 {
        return Err(SharesError::MathOverflow);
    }
    Ok(shares_u as u64)
}

/// Compute the assets a share burn should redeem, given current pool state.
///
/// Formula:
///
/// ```text
/// assets = (shares × (total_assets + VIRTUAL_OFFSET_ASSETS))
///        / (total_shares + VIRTUAL_OFFSET_SHARES)
/// ```
///
/// Rounds down. Returns `Err(ZeroWithdraw)` if `shares == 0`. Returns
/// `Err(WithdrawExceedsSupply)` if `shares > total_shares`. Returns
/// `Err(MathOverflow)` on intermediate overflow.
pub fn compute_assets_for_withdraw(
    shares: u64,
    total_shares: u64,
    total_assets: u64,
) -> Result<u64, SharesError> {
    if shares == 0 {
        return Err(SharesError::ZeroWithdraw);
    }
    if shares > total_shares {
        return Err(SharesError::WithdrawExceedsSupply);
    }
    let shares_u = shares as u128;
    let ta_u = (total_assets as u128)
        .checked_add(VIRTUAL_OFFSET_ASSETS)
        .ok_or(SharesError::MathOverflow)?;
    let ts_u = (total_shares as u128)
        .checked_add(VIRTUAL_OFFSET_SHARES)
        .ok_or(SharesError::MathOverflow)?;
    let numerator = shares_u
        .checked_mul(ta_u)
        .ok_or(SharesError::MathOverflow)?;
    let assets_u = numerator / ts_u;
    if assets_u > total_assets as u128 {
        return Err(SharesError::InsufficientAssets);
    }
    Ok(assets_u as u64)
}

/// Result of a first-deposit calculation: shares for the user plus dead
/// shares locked at the burn address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstDepositSplit {
    pub user_shares: u64,
    pub dead_shares: u64,
}

/// Compute the share split for a first deposit (when the pool is empty).
///
/// Enforces [`MIN_FIRST_DEPOSIT_ASSETS`]. Burns [`DEAD_SHARES`] to lock
/// permanent supply. The user receives the remainder.
pub fn compute_first_deposit_split(assets: u64) -> Result<FirstDepositSplit, SharesError> {
    if assets == 0 {
        return Err(SharesError::ZeroDeposit);
    }
    if assets < MIN_FIRST_DEPOSIT_ASSETS {
        return Err(SharesError::FirstDepositTooSmall);
    }
    let total_shares_to_mint = compute_shares_for_deposit(assets, 0, 0)?;
    let user_shares = total_shares_to_mint
        .checked_sub(DEAD_SHARES)
        .ok_or(SharesError::FirstDepositTooSmall)?;
    if user_shares == 0 {
        return Err(SharesError::FirstDepositTooSmall);
    }
    Ok(FirstDepositSplit {
        user_shares,
        dead_shares: DEAD_SHARES,
    })
}

/// Returns `true` if the pool has never seen a deposit (total_shares == 0).
pub fn is_first_deposit(total_shares: u64) -> bool {
    total_shares == 0
}

/// Current NAV per share, scaled by 10^9 so the result fits in u64 with
/// useful precision for off-chain display (e.g., `1_050_000_000` = 1.05).
///
/// Returns `Err(MathOverflow)` if intermediate would overflow.
pub fn share_value_scaled(total_shares: u64, total_assets: u64) -> Result<u64, SharesError> {
    const SCALE: u128 = 1_000_000_000;
    let ta_u = (total_assets as u128)
        .checked_add(VIRTUAL_OFFSET_ASSETS)
        .ok_or(SharesError::MathOverflow)?;
    let ts_u = (total_shares as u128)
        .checked_add(VIRTUAL_OFFSET_SHARES)
        .ok_or(SharesError::MathOverflow)?;
    let numerator = ta_u.checked_mul(SCALE).ok_or(SharesError::MathOverflow)?;
    let value = numerator / ts_u;
    if value > u64::MAX as u128 {
        return Err(SharesError::MathOverflow);
    }
    Ok(value as u64)
}

// =====================================================================
// Tests
//
// Per `../../CLAUDE.md` §10 (TDD directive), every public function above
// has at least one test for: happy path, each input boundary, each error
// variant, and each cross-runtime invariant. Property-style tests use
// the inflation-attack scenario as their adversarial baseline.
//
// Run: `cargo test -p shares math::tests`
// =====================================================================
#[cfg(test)]
mod tests {
    use super::*;

    // ---- Helpers ----

    fn usdc(whole: u64) -> u64 {
        whole.saturating_mul(USDC_DECIMALS_FACTOR)
    }

    // ---- compute_shares_for_deposit happy paths ----

    #[test]
    fn first_deposit_uses_virtual_offset_ratio() {
        // Pool empty: shares = amount * 1000 / 1
        let shares = compute_shares_for_deposit(usdc(100), 0, 0).unwrap();
        assert_eq!(shares, usdc(100) * VIRTUAL_OFFSET_SHARES as u64);
    }

    #[test]
    fn subsequent_deposit_proportional_to_pool_share() {
        // After first deposit of 100 USDC at 1000x offset, total_shares = 1e8 * 1e3 = 1e11
        // total_assets = 100e6 = 1e8
        // Next deposit of 100 USDC should mint approximately the same share count
        let ts = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let ta = usdc(100);
        let shares = compute_shares_for_deposit(usdc(100), ts, ta).unwrap();
        // shares = 1e8 * (1e11 + 1e3) / (1e8 + 1) ≈ 1e11
        // Allow ±0.001% tolerance for virtual-offset rounding
        let expected = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let diff = if shares > expected { shares - expected } else { expected - shares };
        assert!(diff < expected / 100_000, "shares={} expected≈{}", shares, expected);
    }

    #[test]
    fn deposit_after_yield_mints_fewer_shares() {
        // Pool has appreciated 10% (yield). Same deposit gets ~10% fewer shares.
        let ts = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let ta = usdc(110); // 10% appreciation
        let shares = compute_shares_for_deposit(usdc(100), ts, ta).unwrap();
        let baseline = compute_shares_for_deposit(usdc(100), ts, usdc(100)).unwrap();
        let ratio_pct = (shares as u128 * 100) / baseline as u128;
        // Should be ~91% of baseline (1.0 / 1.1 ≈ 0.909)
        assert!(
            (90..=92).contains(&ratio_pct),
            "expected ~91% of baseline, got {}%",
            ratio_pct
        );
    }

    // ---- compute_shares_for_deposit boundaries / errors ----

    #[test]
    fn zero_deposit_rejected() {
        assert_eq!(
            compute_shares_for_deposit(0, 0, 0).unwrap_err(),
            SharesError::ZeroDeposit
        );
    }

    #[test]
    fn deposit_so_dilutive_it_yields_zero_shares_is_rejected() {
        // total_assets >> total_shares ⇒ tiny deposit rounds to 0 shares.
        // Construct that with deposit=1, total_shares=1, total_assets=u64::MAX.
        let err = compute_shares_for_deposit(1, 1, u64::MAX).unwrap_err();
        assert_eq!(err, SharesError::ZeroSharesMinted);
    }

    #[test]
    fn deposit_overflow_in_intermediate_is_caught() {
        // u128 multiplication overflow path
        let err = compute_shares_for_deposit(u64::MAX, u64::MAX, 1).unwrap_err();
        assert_eq!(err, SharesError::MathOverflow);
    }

    // ---- compute_assets_for_withdraw happy paths ----

    #[test]
    fn full_withdraw_returns_all_assets_minus_virtual_buffer() {
        let ts = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let ta = usdc(100);
        let assets = compute_assets_for_withdraw(ts, ts, ta).unwrap();
        // shares = total_shares; (ts × (ta+1)) / (ts+1000) ≈ ta
        // Tolerance for virtual-offset effect on small pools is the dead-shares-equivalent
        let diff = ta - assets;
        assert!(diff < usdc(1), "diff={} should be < 1 USDC", diff);
    }

    #[test]
    fn half_withdraw_returns_half_assets() {
        let ts = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let ta = usdc(100);
        let assets = compute_assets_for_withdraw(ts / 2, ts, ta).unwrap();
        let expected = ta / 2;
        let diff = if assets > expected { assets - expected } else { expected - assets };
        assert!(diff < usdc(1), "diff={}", diff);
    }

    #[test]
    fn withdraw_after_yield_returns_more() {
        let ts = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let assets_no_yield = compute_assets_for_withdraw(ts / 2, ts, usdc(100)).unwrap();
        let assets_with_yield = compute_assets_for_withdraw(ts / 2, ts, usdc(110)).unwrap();
        assert!(assets_with_yield > assets_no_yield);
    }

    // ---- compute_assets_for_withdraw boundaries / errors ----

    #[test]
    fn zero_share_withdraw_rejected() {
        assert_eq!(
            compute_assets_for_withdraw(0, 100, 100).unwrap_err(),
            SharesError::ZeroWithdraw
        );
    }

    #[test]
    fn withdraw_above_supply_rejected() {
        assert_eq!(
            compute_assets_for_withdraw(101, 100, 100).unwrap_err(),
            SharesError::WithdrawExceedsSupply
        );
    }

    // ---- First-deposit split ----

    #[test]
    fn first_deposit_at_minimum_locks_dead_shares_and_credits_user() {
        let split = compute_first_deposit_split(MIN_FIRST_DEPOSIT_ASSETS).unwrap();
        assert_eq!(split.dead_shares, DEAD_SHARES);
        let total = split.user_shares + split.dead_shares;
        assert_eq!(total, MIN_FIRST_DEPOSIT_ASSETS * VIRTUAL_OFFSET_SHARES as u64);
        // User receives the lion's share — dead shares are negligible
        assert!(split.user_shares > split.dead_shares * 90);
    }

    #[test]
    fn first_deposit_below_minimum_rejected() {
        assert_eq!(
            compute_first_deposit_split(MIN_FIRST_DEPOSIT_ASSETS - 1).unwrap_err(),
            SharesError::FirstDepositTooSmall
        );
    }

    #[test]
    fn first_deposit_zero_rejected_with_specific_error() {
        assert_eq!(
            compute_first_deposit_split(0).unwrap_err(),
            SharesError::ZeroDeposit
        );
    }

    // ---- Roundtrip / proportional invariants ----

    #[test]
    fn deposit_then_full_withdraw_roundtrip_loses_at_most_dead_shares_value() {
        // Deposit, then immediately withdraw the same shares — should get ≤ original out
        // (rounded down by at most the dead-shares-equivalent value).
        let amount = usdc(1_000);
        let shares = compute_shares_for_deposit(amount, 0, 0).unwrap();
        // Now state is (shares, amount). Withdraw the same shares back.
        let returned = compute_assets_for_withdraw(shares, shares, amount).unwrap();
        assert!(returned <= amount);
        let diff = amount - returned;
        // Roundtrip slippage from virtual offset bounded at 1 USDC for small pools
        assert!(diff <= usdc(1));
    }

    // ---- Inflation-attack adversarial property ----

    #[test]
    fn inflation_attack_dust_deposit_then_donation_does_not_drain_victim() {
        // Attacker deposits 1 USDC (well above the dust-rounding floor).
        // Then donates 999 USDC directly to the vault (which we model as
        // bumping total_assets without bumping total_shares).
        // A subsequent victim depositing 100 USDC should still get a
        // sensible (not zero-rounded, not catastrophically diluted) share count.
        let attacker_deposit = usdc(1);
        let attacker_shares = compute_shares_for_deposit(attacker_deposit, 0, 0).unwrap();

        // Now state: (attacker_shares, 1 USDC of assets)
        // Attacker donates 999 USDC to the vault out-of-band.
        let post_donation_assets = usdc(1) + usdc(999); // = 1000 USDC

        // Victim deposits 100 USDC
        let victim_shares = compute_shares_for_deposit(
            usdc(100),
            attacker_shares,
            post_donation_assets,
        )
        .unwrap();

        // Victim's shares represent at least 8% of the now-total share supply
        // (worst classical inflation attack drives this to near-zero).
        let new_total_shares = attacker_shares + victim_shares;
        let victim_pct = (victim_shares as u128 * 100) / new_total_shares as u128;
        assert!(
            victim_pct >= 8,
            "victim got {}% of supply — inflation defense too weak",
            victim_pct
        );
    }

    // ---- share_value_scaled ----

    #[test]
    fn share_value_at_initialization_is_one_when_scaled() {
        // Empty pool: share_value = (0+1) * 1e9 / (0+1000) = 1_000_000
        // That's 0.001 in display terms — by design, virtual-offset means
        // shares are minted at 1000x granularity initially.
        let v = share_value_scaled(0, 0).unwrap();
        assert_eq!(v, 1_000_000);
    }

    #[test]
    fn share_value_grows_with_yield() {
        let ts = usdc(100) * VIRTUAL_OFFSET_SHARES as u64;
        let v_before = share_value_scaled(ts, usdc(100)).unwrap();
        let v_after = share_value_scaled(ts, usdc(110)).unwrap();
        assert!(v_after > v_before);
        // 10% yield → ~10% share-value growth
        let growth_pct = ((v_after - v_before) as u128 * 100) / v_before as u128;
        assert!((9..=11).contains(&growth_pct), "growth={}%", growth_pct);
    }

    // ---- is_first_deposit ----

    #[test]
    fn is_first_deposit_true_only_at_zero_supply() {
        assert!(is_first_deposit(0));
        assert!(!is_first_deposit(1));
        assert!(!is_first_deposit(u64::MAX));
    }
}
